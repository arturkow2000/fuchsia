// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Broadcom STB GPIO controller (brcm,brcmstb-gpio).
//!
//! It serves `fuchsia.hardware.pinimpl` for the GPIO core driver, and forwards the pin metadata
//! from the board driver, which tells the GPIO core driver which pins to publish (none if the board
//! driver passes no pin metadata). Pins are numbered as `32 * bank + bit`.
//!
//! The GPIO controller handles the direction, level and drive type of the pins. On the BCM2712, the
//! pull and function of the pins are handled by a pin controller next to it, which the driver also
//! drives: the board driver must provide its registers ("pinctrl" MMIO) and its devicetree
//! compatible string. The pin controller numbers the pins the same way, and also has pins without a
//! GPIO, which only support `Configure`.
//!
//! The board driver passes the devicetree properties as `fuchsia.driver.metadata.Dictionary`
//! metadata:
//! - `pinctrl-compatible` (required): the `compatible` string of the pin controller.
//! - `gpio-bank-widths` (required): the number of pins in each bank (`brcm,gpio-bank-widths`).
//!
//! Interrupts are not supported yet.

mod debug;
mod gpio;
mod pinctrl;
mod registers;

use fdf_component::{
    Driver, DriverContext, DriverError, Node, NodeBuilder, ServiceOffer, driver_register,
};
use fdf_metadata::MetadataServer;
use fidl_fuchsia_driver_metadata::DictionaryValue;
use fidl_next::{Request, Responder, ServerEnd};
use fidl_next_fuchsia_hardware_gpio::BufferMode;
use fidl_next_fuchsia_hardware_pin::{Configuration, DriveType};
use fidl_next_fuchsia_hardware_pinimpl as fpinimpl;
use fidl_next_fuchsia_hardware_pinimpl::pin_impl::{
    Configure, ConfigureInterrupt, GetInterrupt, Read, ReleaseInterrupt, SetBufferMode,
};
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use fuchsia_sync::Mutex;
use futures::StreamExt;
use log::{error, info, warn};
use mmio::region::MmioRegion;
use mmio::vmo::VmoMemory;
use pdev::{PdevExt, PlatformDevice};
use pinctrl::Pinctrl;
use std::sync::Arc;
use zx::Status;

use crate::gpio::{BankWidths, Gpio};
use crate::pinctrl::pin::{FunctionNumber, PinDesc};
use crate::registers::PadPull;

struct BrcmstbGpio {
    _node: Node,
    _scope: fasync::Scope,
}

driver_register!(BrcmstbGpio);

/// The ID of the metadata holding the pin controller's compatible string.
const DICTIONARY_METADATA_ID: &str = "fuchsia.driver.metadata.Dictionary";
/// The key of the pin controller's compatible string in the dictionary metadata.
const PINCTRL_COMPATIBLE_KEY: &str = "pinctrl-compatible";
/// The key of the GPIO bank widths in the dictionary metadata.
const GPIO_BANK_WIDTHS_KEY: &str = "gpio-bank-widths";

struct DriverImpl {
    gpio: Gpio<MmioRegion<VmoMemory>>,
    pinctrl: Pinctrl<MmioRegion<VmoMemory>>,
}
impl DriverImpl {
    fn read(&self, pin: u32) -> Result<bool, Status> {
        self.gpio.locate(pin).map(|pin| self.gpio.read(pin)).ok_or(Status::NOT_FOUND)
    }

    fn set_buffer_mode(&mut self, pin: u32, mode: BufferMode) -> Result<(), Status> {
        self.gpio
            .locate(pin)
            .map(|pin| match mode {
                BufferMode::Input => self.gpio.set_as_input(pin),
                BufferMode::OutputHigh => self.gpio.set_as_output(pin, true),
                BufferMode::OutputLow => self.gpio.set_as_output(pin, false),
            })
            .ok_or(Status::NOT_FOUND)
    }

    fn configure(&mut self, pin: u32, config: Configuration) -> Result<Configuration, Status> {
        let pin_gpio = self.gpio.locate(pin);
        let pin_ctrl = self.pinctrl.pin(pin);
        if pin_gpio.is_none() && pin_ctrl.is_none() {
            return Err(Status::NOT_FOUND);
        }

        let Configuration {
            pull,
            function,
            drive_strength_ua,
            drive_type,
            power_source,
            wake_vector,
            slew_rate,
            function_name,
            drive_strength,
            input_buffer_enabled,
        } = config;
        if drive_strength_ua.is_some()
            || power_source.is_some()
            || wake_vector.is_some()
            || slew_rate.is_some()
            || drive_strength.is_some()
            || input_buffer_enabled.is_some()
        {
            return Err(Status::NOT_SUPPORTED);
        }

        // Check everything before making any changes.
        let open_drain = match (drive_type, pin_gpio) {
            (None, _) => None,
            (Some(_), None) => return Err(Status::NOT_SUPPORTED),
            (Some(DriveType::PushPull), Some(location)) => Some((location, false)),
            (Some(DriveType::OpenDrain), Some(location)) => Some((location, true)),
            (Some(_), Some(_)) => return Err(Status::NOT_SUPPORTED),
        };

        let pull = pull
            .map(|pull| {
                if pin_ctrl.is_some_and(PinDesc::supports_pull) {
                    PadPull::try_from(pull).map_err(|()| Status::NOT_SUPPORTED)
                } else {
                    Err(Status::NOT_SUPPORTED)
                }
            })
            .transpose()?;

        let function = match (function.is_some() || function_name.is_some(), pin_ctrl) {
            (false, _) => None,
            (true, Some(pin)) => match (function, function_name.as_deref()) {
                (Some(_), Some(_)) | (None, None) => {
                    return Err(Status::INVALID_ARGS);
                }
                (Some(function), _) => Some(
                    u8::try_from(function)
                        .ok()
                        .and_then(FunctionNumber::new)
                        .and_then(|number| pin.function(number))
                        .ok_or(Status::NOT_SUPPORTED)?,
                ),
                (None, Some(name)) => {
                    Some(pin.name_to_function(name).ok_or(Status::NOT_SUPPORTED)?)
                }
            },
            (true, None) => return Err(Status::NOT_SUPPORTED),
        };

        // Apply changes
        if let Some((pin, enable)) = open_drain {
            self.gpio.set_open_drain(pin, enable);
        }
        if let Some(pin) = pin_ctrl {
            if let Some(pull) = pull {
                self.pinctrl.set_pull(pin, pull);
            }
            if let Some(function) = function {
                self.pinctrl.set_function(pin, function.number);
            }
        }

        // Report updated status.
        let mut new_config = Configuration::default();
        if let Some(pin) = pin_gpio {
            new_config.drive_type = Some(
                match open_drain.map_or_else(|| self.gpio.open_drain(pin), |(_, enable)| enable) {
                    true => DriveType::OpenDrain,
                    false => DriveType::PushPull,
                },
            );
        }

        if let Some(pin) = pin_ctrl {
            new_config.pull = pull.or_else(|| self.pinctrl.pull(pin)).map(|pull| pull.into());
            new_config.function_name = Some(
                function.map_or_else(|| self.pinctrl.function(pin).to_string(), |f| f.to_string()),
            );
        }
        Ok(new_config)
    }
}

struct PinImplServer {
    imp: Arc<Mutex<DriverImpl>>,
}

impl fpinimpl::PinImplLocalServerHandler for PinImplServer {
    async fn read(&mut self, request: Request<Read>, responder: Responder<Read>) {
        let result = self.imp.lock().read(request.payload().pin);
        let _ = match result {
            Ok(value) => responder.respond(value).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn set_buffer_mode(
        &mut self,
        request: Request<SetBufferMode>,
        responder: Responder<SetBufferMode>,
    ) {
        let payload = request.payload();
        let result = self.imp.lock().set_buffer_mode(payload.pin, payload.mode);
        let _ = match result {
            Ok(()) => responder.respond(()).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn configure_interrupt(
        &mut self,
        _request: Request<ConfigureInterrupt>,
        responder: Responder<ConfigureInterrupt>,
    ) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn get_interrupt(
        &mut self,
        _request: Request<GetInterrupt>,
        responder: Responder<GetInterrupt>,
    ) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn release_interrupt(
        &mut self,
        _request: Request<ReleaseInterrupt>,
        responder: Responder<ReleaseInterrupt>,
    ) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn configure(&mut self, request: Request<Configure>, responder: Responder<Configure>) {
        let payload = request.payload();
        let result = self.imp.lock().configure(payload.pin, payload.config);
        let _ = match result {
            Ok(new_config) => responder.respond(new_config).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn on_unknown_interaction(&mut self, ordinal: u64) {
        warn!("Unknown PinImpl method ordinal: {ordinal:#x}");
    }
}

struct Service {
    imp: Arc<Mutex<DriverImpl>>,
    scope: fasync::ScopeHandle,
}

impl fpinimpl::ServiceHandler for Service {
    fn device(&self, server_end: ServerEnd<fpinimpl::PinImpl>) {
        let server = PinImplServer { imp: self.imp.clone() };
        self.scope.spawn_local(async move {
            let _ = fidl_next::ServerDispatcher::new(server_end).run_local(server).await;
        });
    }
}

impl Driver for BrcmstbGpio {
    const NAME: &str = "brcmstb-gpio";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        // The name of the node, given by the board driver, tells the controllers apart in logs.
        let node_name = context.node_name().unwrap_or(Self::NAME).to_string();
        let node = context.take_node()?;
        let pdev = context.connect_to_pdev()?;

        // The GPIO controller's own registers come first, then those of its pin controller.
        let mmio = pdev
            .map_mmio_by_id(0)
            .await
            .inspect_err(|e| error!("Failed to map GPIO registers: {e}"))?;
        let metadata = Metadata::get(&pdev).await?;
        let pinctrl = connect_pinctrl(&pdev, &metadata.pinctrl_compatible).await?;
        let gpio = Gpio::new(mmio, metadata.gpio_bank_widths).inspect_err(|e| {
            error!("Invalid {GPIO_BANK_WIDTHS_KEY} for the GPIO registers: {e}")
        })?;
        let pin_names = debug::pin_names(&pdev).await;
        debug::dump(&node_name, &metadata.pinctrl_compatible, &pin_names, &gpio, &pinctrl);
        let imp = Arc::new(Mutex::new(DriverImpl { gpio, pinctrl }));

        let scope = fasync::Scope::new_with_name(Self::NAME);

        let mut outgoing = ServiceFs::new();
        let offer = ServiceOffer::<fpinimpl::Service>::new_next()
            .add_default_named_next(
                &mut outgoing,
                "default",
                Service { imp, scope: scope.to_handle() },
            )
            .build_driver_offer();
        let mut child = NodeBuilder::new(Self::NAME).add_offer(offer);

        // The pin metadata tells the GPIO core driver which pins to publish. Without it, the
        // board doesn't use any pin of this controller.
        match MetadataServer::new("fuchsia.hardware.pinimpl.Metadata")
            .forward_from_pdev_next(&pdev)
            .await
        {
            Ok(metadata_server) => {
                if let Some(offer) =
                    metadata_server.serve(&mut outgoing, scope.to_handle(), "default")
                {
                    child = child.add_offer(offer);
                }
            }
            Err(Status::NOT_FOUND) => info!("No pin metadata: no pins are published"),
            Err(e) => {
                error!("Failed to forward pin metadata: {e}");
                return Err(e.into());
            }
        }

        node.add_child(child.build()).await?;

        context.serve_outgoing(&mut outgoing)?;
        scope.spawn(outgoing.collect());

        Ok(Self { _node: node, _scope: scope })
    }

    async fn stop(self) {}
}

/// The devicetree properties passed by the board driver.
struct Metadata {
    pinctrl_compatible: String,
    gpio_bank_widths: BankWidths,
}

impl Metadata {
    async fn get(pdev: &impl PlatformDevice) -> Result<Self, DriverError> {
        let dictionary = match pdev.get_dictionary_metadata(DICTIONARY_METADATA_ID).await {
            Ok(dictionary) => dictionary,
            Err(e) => {
                error!("Failed to get metadata: {e}");
                return Err(e);
            }
        };
        let mut pinctrl_compatible = None;
        let mut gpio_bank_widths = None;
        for entry in dictionary.entries.into_iter().flatten() {
            match (entry.key.as_str(), entry.value) {
                (PINCTRL_COMPATIBLE_KEY, DictionaryValue::Str(compatible)) => {
                    pinctrl_compatible = Some(compatible);
                }
                (GPIO_BANK_WIDTHS_KEY, DictionaryValue::Int64Vec(widths)) => {
                    let widths = parse_bank_widths(&widths).ok_or_else(|| {
                        error!("Invalid {GPIO_BANK_WIDTHS_KEY}: {widths:?}");
                        Status::INVALID_ARGS
                    })?;
                    gpio_bank_widths = Some(widths);
                }
                (key, _) => warn!("Ignoring metadata entry {key}"),
            }
        }
        pinctrl_compatible
            .or_else(|| {
                error!("{PINCTRL_COMPATIBLE_KEY} is not set");
                None
            })
            .zip(gpio_bank_widths.or_else(|| {
                error!("{GPIO_BANK_WIDTHS_KEY} is not set");
                None
            }))
            .ok_or(DriverError::Status(Status::NOT_FOUND))
            .map(|(pinctrl_compatible, gpio_bank_widths)| Self {
                pinctrl_compatible,
                gpio_bank_widths,
            })
    }
}

/// Returns the bank widths in `widths`, or `None` if there are more than `MAX_BANKS` or a width is
/// out of range.
fn parse_bank_widths(widths: &[i64]) -> Option<BankWidths> {
    let mut bank_widths = BankWidths::new();
    for width in widths {
        bank_widths.try_push(u32::try_from(*width).ok()?).ok()?;
    }
    Some(bank_widths)
}

/// Returns the pin controller compatible with `compatible`.
async fn connect_pinctrl(
    pdev: &impl PlatformDevice<Mmio = MmioRegion<VmoMemory>>,
    compatible: &str,
) -> Result<Pinctrl<MmioRegion<VmoMemory>>, DriverError> {
    let mmio = pdev
        .map_mmio_by_name("pinctrl")
        .await
        .inspect_err(|e| error!("Failed to map pin controller registers: {e}"))?;
    let pinctrl = pinctrl::ControllerVariant::from_compatible(compatible)
        .ok_or(DriverError::Status(Status::NOT_FOUND))
        .and_then(|variant| Pinctrl::new(mmio, variant).map_err(DriverError::Status))
        .inspect_err(|e| error!("Failed to create pin controller {compatible}: {e}"))?;
    info!("Using pin controller {compatible}");
    Ok(pinctrl)
}

#[cfg(test)]
mod tests {
    use fidl_next_fuchsia_hardware_pin::Pull;
    use mmio::Mmio;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    use crate::registers::BANK_SIZE;

    use super::*;

    const ODEN: usize = 0x00;
    const DATA: usize = 0x04;
    const IODIR: usize = 0x08;

    /// The size of the largest pin controller register block.
    pub(crate) const PINCTRL_SIZE: usize = 0x30;

    #[derive(Debug, Clone, Copy)]
    enum Bank {
        Fake,
        C0,
        C0AON,
    }

    impl Bank {
        fn gpio_bank_widths(self) -> BankWidths {
            match self {
                Self::Fake => BankWidths::try_from(&[32u32, 32][..]).unwrap(),
                Self::C0 => BankWidths::try_from(&[32u32, 22][..]).unwrap(),
                Self::C0AON => BankWidths::try_from(&[17, 6][..]).unwrap(),
            }
        }

        fn pinctrl_variant(self) -> pinctrl::ControllerVariant {
            match self {
                Self::Fake => pinctrl::ControllerVariant::C0,
                Self::C0 => pinctrl::ControllerVariant::C0,
                Self::C0AON => pinctrl::ControllerVariant::C0AON,
            }
        }
    }

    /// Returns zeroed registers of `size` bytes.
    pub(crate) fn registers(size: usize) -> MmioRegion<VmoMemory> {
        let vmo = zx::Vmo::create(size as u64).unwrap();
        VmoMapping::map(0, size, vmo).unwrap()
    }

    fn driver(bank: Bank) -> DriverImpl {
        DriverImpl {
            gpio: Gpio::new(registers(BANK_SIZE * 2), bank.gpio_bank_widths()).unwrap(),
            pinctrl: Pinctrl::new(registers(PINCTRL_SIZE), bank.pinctrl_variant()).unwrap(),
        }
    }

    fn gpio_reg(driver: &DriverImpl, bank: usize, offset: usize) -> u32 {
        driver.gpio.mmio().load32(bank * BANK_SIZE + offset)
    }

    fn set_pinctrl_reg(driver: &mut DriverImpl, word: usize, value: u32) {
        driver.pinctrl.mmio_mut().store32(word * 4, value)
    }

    fn pinctrl_reg(driver: &DriverImpl, word: usize) -> u32 {
        driver.pinctrl.mmio().load32(word * 4)
    }

    #[fuchsia::test]
    fn gpio_read() {
        let mut driver = driver(Bank::Fake);
        driver.gpio.mmio_mut().store32(BANK_SIZE + DATA, 1 << 5);
        assert_eq!(driver.read(37), Ok(true));
        assert_eq!(driver.read(36), Ok(false));
        assert_eq!(driver.read(5), Ok(false));
    }

    #[fuchsia::test]
    fn set_buffer_mode() {
        let mut driver = driver(Bank::Fake);
        driver.gpio.mmio_mut().store32(DATA, 0b1000);
        driver.gpio.mmio_mut().store32(IODIR, 0b1111);
        driver.gpio.update_dat_shadow();

        driver.set_buffer_mode(1, BufferMode::OutputHigh).unwrap();
        assert_eq!(gpio_reg(&driver, 0, DATA), 0b1010);
        assert_eq!(gpio_reg(&driver, 0, IODIR), 0b1101);

        driver.set_buffer_mode(3, BufferMode::OutputLow).unwrap();
        assert_eq!(gpio_reg(&driver, 0, DATA), 0b0010);
        assert_eq!(gpio_reg(&driver, 0, IODIR), 0b0101);

        driver.set_buffer_mode(1, BufferMode::Input).unwrap();
        assert_eq!(gpio_reg(&driver, 0, DATA), 0b0010);
        assert_eq!(gpio_reg(&driver, 0, IODIR), 0b0111);

        driver.set_buffer_mode(32, BufferMode::OutputHigh).unwrap();
        assert_eq!(gpio_reg(&driver, 1, DATA), 0b1);
        assert_eq!(gpio_reg(&driver, 1, IODIR), 0);
        assert_eq!(gpio_reg(&driver, 0, DATA), 0b0010);
    }

    #[fuchsia::test]
    fn configure_drive_type() {
        let mut driver = driver(Bank::Fake);
        let drive_type = |driver: &mut DriverImpl, drive_type| {
            let config = Configuration { drive_type, ..Default::default() };
            driver.configure(33, config).map(|c| c.drive_type)
        };

        assert_eq!(
            drive_type(&mut driver, Some(DriveType::OpenDrain)),
            Ok(Some(DriveType::OpenDrain))
        );
        assert_eq!(gpio_reg(&driver, 1, ODEN), 0b10);

        // An empty configuration returns the current one.
        assert_eq!(drive_type(&mut driver, None), Ok(Some(DriveType::OpenDrain)));

        assert_eq!(
            drive_type(&mut driver, Some(DriveType::PushPull)),
            Ok(Some(DriveType::PushPull))
        );
        assert_eq!(gpio_reg(&driver, 1, ODEN), 0);
    }

    #[fuchsia::test]
    fn configure_unsupported() {
        let mut driver = driver(Bank::Fake);

        let config = Configuration {
            drive_type: Some(DriveType::OpenDrain),
            drive_strength_ua: Some(4000),
            ..Default::default()
        };
        assert_eq!(driver.configure(0, config), Err(Status::NOT_SUPPORTED));
        let config =
            Configuration { drive_type: Some(DriveType::OpenSource), ..Default::default() };
        assert_eq!(driver.configure(0, config), Err(Status::NOT_SUPPORTED));
        // Nothing was written.
        assert_eq!(gpio_reg(&driver, 0, ODEN), 0);
    }

    #[fuchsia::test]
    fn invalid_pin() {
        let mut driver = driver(Bank::Fake);

        assert_eq!(driver.read(64), Err(Status::NOT_FOUND));
        assert_eq!(driver.set_buffer_mode(64, BufferMode::Input), Err(Status::NOT_FOUND));
        assert_eq!(driver.configure(u32::MAX, Configuration::default()), Err(Status::NOT_FOUND));
    }

    #[fuchsia::test]
    fn configure_pull() {
        let mut driver = driver(Bank::C0AON);
        // AON GPIO 13: pull in word 7, bits 17:16 (`AGPIO_REGS(13, 4, 5, 7, 8)`).
        set_pinctrl_reg(&mut driver, 7, 0xffff_ffff);

        let config = Configuration { pull: Some(Pull::None), ..Default::default() };
        let new_config = driver.configure(13, config).unwrap();
        assert_eq!(new_config.pull, Some(Pull::None));
        assert_eq!(pinctrl_reg(&driver, 7), 0xfffc_ffff);

        let config = Configuration { pull: Some(Pull::Up), ..Default::default() };
        let new_config = driver.configure(13, config).unwrap();
        assert_eq!(
            new_config,
            Configuration {
                pull: Some(Pull::Up),
                function: None,
                function_name: Some("gpio".to_string()),
                drive_type: Some(DriveType::PushPull),
                ..Default::default()
            }
        );
        assert_eq!(pinctrl_reg(&driver, 7), 0xfffe_ffff);

        let config = Configuration { pull: Some(Pull::BusHold), ..Default::default() };
        assert_eq!(driver.configure(13, config), Err(Status::NOT_SUPPORTED));
        assert_eq!(pinctrl_reg(&driver, 7), 0xfffe_ffff);
    }

    #[fuchsia::test]
    fn configure_function() {
        let mut driver = driver(Bank::C0AON);
        // AON GPIO 13: function in word 4, bits 23:20.
        const TEST_PIN: u32 = 13;
        // check function setting using both number and name
        fn test_both(
            driver: &mut DriverImpl,
            number: u64,
            name: &str,
            f: impl Fn(Result<&str, Status>),
        ) {
            let config = Configuration { function: Some(number), ..Default::default() };
            let get_name = |c: Configuration| {
                assert!(c.function.is_none());
                c.function_name.unwrap()
            };
            f(driver.configure(TEST_PIN, config).map(get_name).as_deref().map_err(Clone::clone));
            f(driver
                .configure(
                    TEST_PIN,
                    Configuration { function_name: Some(name.to_string()), ..Default::default() },
                )
                .map(get_name)
                .as_deref()
                .map_err(Clone::clone));
        }

        let configure = |driver: &mut DriverImpl, function, name: Option<&str>| {
            let config = Configuration {
                function,
                function_name: name.map(str::to_string),
                ..Default::default()
            };
            driver.configure(TEST_PIN, config)
        };

        test_both(&mut driver, 6, "arm_jtag", |n| assert_eq!(n, Ok("arm_jtag")));
        assert_eq!(pinctrl_reg(&driver, 4), 6 << 20);
        test_both(&mut driver, 1, "bsc_m1", |n| assert_eq!(n, Ok("bsc_m1")));
        test_both(&mut driver, 8, "vc_i2c3", |n| assert_eq!(n, Ok("vc_i2c3")));
        test_both(&mut driver, 0, "gpio", |n| assert_eq!(n, Ok("gpio")));
        assert_eq!(pinctrl_reg(&driver, 4), 0);

        assert_eq!(configure(&mut driver, Some(1), Some("arm_jtag")), Err(Status::INVALID_ARGS));
        assert_eq!(configure(&mut driver, None, Some("spdif_out")), Err(Status::NOT_SUPPORTED));
        assert_eq!(configure(&mut driver, Some(9), None), Err(Status::NOT_SUPPORTED));
        assert_eq!(configure(&mut driver, Some(16), None), Err(Status::NOT_SUPPORTED));
        assert_eq!(configure(&mut driver, None, Some("alt2")), Err(Status::NOT_SUPPORTED));
        assert_eq!(pinctrl_reg(&driver, 4), 0);
    }

    #[fuchsia::test]
    fn configure_pin_without_pull() {
        let mut driver = driver(Bank::C0AON);
        // AON SGPIO 4: function in word 1, bits 3:0, and no pull.
        const TEST_PIN: u32 = 36;

        let config = Configuration { function: Some(2), ..Default::default() };
        let new_config = driver.configure(TEST_PIN, config).unwrap();
        assert_eq!(new_config.function, None);
        assert_eq!(new_config.function_name.as_deref(), Some("bsc_m2"));
        assert_eq!(new_config.pull, None);
        assert_eq!(pinctrl_reg(&driver, 1), 2);

        let config = Configuration { pull: Some(Pull::Up), ..Default::default() };
        assert_eq!(driver.configure(TEST_PIN, config), Err(Status::NOT_SUPPORTED));
    }

    #[fuchsia::test]
    fn configure_pinctrl_only_pin() {
        let mut driver = driver(Bank::C0);
        // EMMC_CMD: pull in word 11, bits 3:2, and no function select.
        const TEST_PIN: u32 = 54;
        let config = Configuration { pull: Some(Pull::Down), ..Default::default() };
        let new_config = driver.configure(TEST_PIN, config).unwrap();
        assert_eq!(new_config.drive_type, None);
        assert_eq!(new_config.function_name.as_deref(), Some("emmc"));
        assert_eq!(pinctrl_reg(&driver, 11), 1 << 2);

        let config = Configuration { drive_type: Some(DriveType::OpenDrain), ..Default::default() };
        assert_eq!(driver.configure(TEST_PIN, config), Err(Status::NOT_SUPPORTED));
        let config = Configuration { function: Some(1), ..Default::default() };
        assert_eq!(driver.configure(TEST_PIN, config), Err(Status::NOT_SUPPORTED));
        assert_eq!(driver.read(TEST_PIN), Err(Status::NOT_FOUND));
    }
}

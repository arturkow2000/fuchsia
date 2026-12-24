// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Raspberry Pi RP1 I/O controller, which the Raspberry Pi 5 has behind PCIe.
//!
//! RP1 is one PCI function with its peripherals (UART, SPI, I2C, GPIO, Ethernet, USB...) at fixed
//! offsets in BAR 1. The driver checks that it's an RP1 C0, then publishes each peripheral as a
//! platform device (VID RASPBERRYPI, PID RP1, DID per block, instance ID per instance), like the
//! platform bus does: a child node that serves `fuchsia.hardware.platform.device.Service`, and a
//! composite node spec `rp1-{name}` with a `pdev` parent, so that composite drivers with
//! `primary parent "pdev"` can bind.
//!
//! The driver binds to a composite that the board driver adds from the devicetree: RP1's PCI
//! function (`pci`) and the platform device of the devicetree's `rp1` node (`pdev`). The latter
//! has the metadata of the peripherals, which their platform devices forward (see `pdev_server`).
//!
//! For now the peripherals only get their registers and metadata: see `pdev_server` for what's
//! missing.

mod pdev_server;
mod peripherals;
mod registers;

use fdf_component::{
    Driver, DriverContext, DriverError, Node, NodeBuilder, ServiceOffer, driver_register,
};
use fidl::endpoints::ClientEnd;
use fidl_fuchsia_driver_framework::NodeControllerMarker;
use fidl_fuchsia_hardware_pci as fpci;
use fidl_next_fuchsia_driver_framework as fdf_framework;
use fidl_next_fuchsia_hardware_platform_device as fpdev;
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use futures::StreamExt;
use log::{error, info};
use mmio::vmo::VmoMapping;
use pdev::PdevExt;
use std::sync::Arc;
use zx::Status;

use crate::pdev_server::{MmioSlice, PdevService, Resources};
use crate::peripherals::{PERIPHERALS, Peripheral};
use crate::registers::{RP1_C0_CHIP_ID, SYSINFO_SIZE, SysinfoRegs};

/// The instance of the PCI parent in the composite.
const PCI_INSTANCE: &str = "pci";
/// The BAR with the peripherals.
const PERIPHERAL_BAR: u32 = 1;
/// The size of BAR 1. Linux refuses a smaller BAR 1 (it means that the firmware didn't set RP1 up).
const PERIPHERAL_BAR_SIZE: u64 = 0x40_0000;
/// The name of the platform device service in the outgoing directory and in the composite specs.
const PDEV_SERVICE: &str = "fuchsia.hardware.platform.device.Service";

struct Rp1 {
    _node: Node,
    _children: Vec<ClientEnd<NodeControllerMarker>>,
    _scope: fasync::Scope,
}

driver_register!(Rp1);

impl Driver for Rp1 {
    const NAME: &str = "rp1";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let node = context.take_node()?;
        let bar = peripheral_bar(&context).await?;
        check_chip(&bar)?;
        let board = context
            .connect_to_pdev()
            .inspect_err(|e| error!("Failed to connect to the board's platform device: {e}"))?;

        let composite_manager = context
            .incoming
            .connect_protocol_next::<fdf_framework::CompositeNodeManager>()
            .inspect_err(|e| error!("Failed to connect to CompositeNodeManager: {e}"))?
            .spawn();

        let scope = fasync::Scope::new_with_name(Self::NAME);
        let mut outgoing = ServiceFs::new();
        let mut children = Vec::with_capacity(PERIPHERALS.len());
        for peripheral in PERIPHERALS {
            let resources =
                Arc::new(Resources { peripheral, mmios: slice_regions(&bar, peripheral)? });
            let offer = ServiceOffer::<fpdev::Service>::new_next()
                .add_default_named_next(
                    &mut outgoing,
                    peripheral.name.to_string(),
                    PdevService { resources, board: board.clone(), scope: scope.to_handle() },
                )
                .build_zircon_offer_next();
            // The driver framework adds the `fuchsia.Service` property for the offered service.
            let args = NodeBuilder::new(peripheral.name)
                .add_property(
                    bind_fuchsia::BIND_PROTOCOL,
                    bind_fuchsia_platform::BIND_PROTOCOL_DEVICE,
                )
                .add_property(
                    bind_fuchsia::BIND_PLATFORM_DEV_VID,
                    bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_VID_RASPBERRYPI,
                )
                .add_property(
                    bind_fuchsia::BIND_PLATFORM_DEV_PID,
                    bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_PID_RP1,
                )
                .add_property(bind_fuchsia::BIND_PLATFORM_DEV_DID, peripheral.did)
                .add_property(bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID, peripheral.instance)
                .add_offer(offer)
                .build();
            let child = node
                .add_child(args)
                .await
                .inspect_err(|e| error!("Failed to add the node of {}: {e}", peripheral.name))?;
            children.push(child);

            match composite_manager.add_spec_with(composite_spec(peripheral)).await {
                Ok(Ok(_)) | Ok(Err(fdf_framework::CompositeNodeSpecError::AlreadyExists)) => {}
                Ok(Err(e)) => {
                    error!("Failed to add the composite node spec of {}: {e:?}", peripheral.name);
                    return Err(Status::INTERNAL.into());
                }
                Err(e) => {
                    error!("Failed to add the composite node spec of {}: {e}", peripheral.name);
                    return Err(Status::INTERNAL.into());
                }
            }
        }

        context.serve_outgoing(&mut outgoing)?;
        scope.spawn(outgoing.collect());

        info!("Published {} RP1 peripherals", PERIPHERALS.len());
        Ok(Self { _node: node, _children: children, _scope: scope })
    }

    async fn stop(self) {}
}

/// Returns the VMO of BAR 1.
async fn peripheral_bar(context: &DriverContext) -> Result<zx::Vmo, DriverError> {
    let pci = context
        .incoming
        .service::<fpci::ServiceProxy>()
        .instance(PCI_INSTANCE)
        .connect()
        .inspect_err(|e| error!("Failed to connect to the PCI service: {e}"))?
        .connect_to_device()
        .map_err(|e| {
            error!("Failed to connect to the PCI device: {e:?}");
            Status::NOT_FOUND
        })?;
    let bar = pci
        .get_bar(PERIPHERAL_BAR)
        .await
        .map_err(|e| {
            error!("Failed to get BAR {PERIPHERAL_BAR}: {e:?}");
            Status::INTERNAL
        })?
        .map_err(|raw| {
            let status = Status::err_from_raw(raw);
            error!("Failed to get BAR {PERIPHERAL_BAR}: {status}");
            status
        })?;
    let fpci::BarResult::Vmo(vmo) = bar.result else {
        error!("BAR {PERIPHERAL_BAR} isn't a memory BAR");
        return Err(Status::WRONG_TYPE.into());
    };
    if bar.size < PERIPHERAL_BAR_SIZE {
        error!(
            "BAR {PERIPHERAL_BAR} is {:#x} bytes instead of {PERIPHERAL_BAR_SIZE:#x}: is the \
             firmware running?",
            bar.size
        );
        return Err(Status::NOT_SUPPORTED.into());
    }
    Ok(vmo)
}

/// Fails unless the chip is an RP1 C0, the only one that the peripheral table is for.
fn check_chip(bar: &zx::Vmo) -> Result<(), DriverError> {
    let vmo = bar.duplicate_handle(zx::Rights::SAME_RIGHTS)?;
    let sysinfo = SysinfoRegs::new(
        VmoMapping::map(0, SYSINFO_SIZE, vmo)
            .inspect_err(|e| error!("Failed to map the sysinfo registers: {e}"))?,
    );
    let chip_id = sysinfo.chip_id().read().0;
    let platform = sysinfo.platform().read();
    if chip_id != RP1_C0_CHIP_ID {
        error!("Unsupported RP1 chip ID {chip_id:#010x}, expected {RP1_C0_CHIP_ID:#010x}");
        return Err(Status::NOT_SUPPORTED.into());
    }
    info!(
        "Found RP1 C0 (chip ID {chip_id:#010x}, ASIC {}, FPGA {})",
        platform.asic(),
        platform.fpga()
    );
    Ok(())
}

/// Returns the register regions of `peripheral` as slices of `bar`.
fn slice_regions(bar: &zx::Vmo, peripheral: &Peripheral) -> Result<Vec<MmioSlice>, DriverError> {
    let page_size = u64::from(zx::system_get_page_size());
    peripheral
        .regions
        .iter()
        .map(|region| {
            let vmo = bar
                .create_child(
                    zx::VmoChildOptions::SLICE,
                    region.offset,
                    region.size.next_multiple_of(page_size),
                )
                .inspect_err(|e| {
                    error!("Failed to slice {} {} out of BAR 1: {e}", peripheral.name, region.name)
                })?;
            Ok(MmioSlice { vmo, size: region.size })
        })
        .collect()
}

/// Returns the composite node spec of `peripheral`, with the `pdev` parent that the platform bus
/// would add (see `PlatformBus::AddCompositeNodeSpec`).
fn composite_spec(peripheral: &Peripheral) -> fdf_framework::CompositeNodeSpec {
    let int = fdf_framework::NodePropertyValue::IntValue;
    let ids = [
        (bind_fuchsia::BIND_PROTOCOL, bind_fuchsia_platform::BIND_PROTOCOL_DEVICE),
        (
            bind_fuchsia::BIND_PLATFORM_DEV_VID,
            bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_VID_RASPBERRYPI,
        ),
        (
            bind_fuchsia::BIND_PLATFORM_DEV_PID,
            bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_PID_RP1,
        ),
        (bind_fuchsia::BIND_PLATFORM_DEV_DID, peripheral.did),
        (bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID, peripheral.instance),
    ];
    let bind_rules = ids
        .iter()
        .map(|&(key, value)| fdf_framework::BindRule2 {
            key: key.to_string(),
            condition: fdf_framework::Condition::Accept,
            values: vec![int(value)],
        })
        .collect();
    let mut properties: Vec<_> = ids
        .iter()
        .map(|&(key, value)| fdf_framework::NodeProperty2 {
            key: key.to_string(),
            value: int(value),
        })
        .collect();
    properties.push(fdf_framework::NodeProperty2 {
        key: bind_fuchsia::SERVICE.to_string(),
        value: fdf_framework::NodePropertyValue::StringValue(PDEV_SERVICE.to_string()),
    });
    fdf_framework::CompositeNodeSpec {
        name: Some(format!("rp1-{}", peripheral.name)),
        parents2: Some(vec![fdf_framework::ParentSpec2 { bind_rules, properties }]),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int_values(rules: &[fdf_framework::BindRule2], key: &str) -> Vec<u32> {
        rules
            .iter()
            .filter(|rule| rule.key == key)
            .flat_map(|rule| &rule.values)
            .map(|value| match value {
                fdf_framework::NodePropertyValue::IntValue(v) => *v,
                other => panic!("{key} isn't an int: {other:?}"),
            })
            .collect()
    }

    #[fuchsia::test]
    fn composite_spec_matches_the_child() {
        let uart = PERIPHERALS.iter().find(|p| p.name == "uart2").unwrap();
        let spec = composite_spec(uart);
        assert_eq!(spec.name.as_deref(), Some("rp1-uart2"));
        let parents = spec.parents2.unwrap();
        assert_eq!(parents.len(), 1);
        let rules = &parents[0].bind_rules;
        assert_eq!(
            int_values(rules, bind_fuchsia::BIND_PLATFORM_DEV_DID),
            [bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_DID_RP1_UART]
        );
        assert_eq!(int_values(rules, bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID), [2]);
        assert!(parents[0].properties.iter().any(|p| p.key == bind_fuchsia::SERVICE
            && p.value == fdf_framework::NodePropertyValue::StringValue(PDEV_SERVICE.to_string())));
    }

    #[fuchsia::test]
    fn slices_are_page_rounded() {
        let bar = zx::Vmo::create(PERIPHERAL_BAR_SIZE).unwrap();
        let gpio = PERIPHERALS.iter().find(|p| p.name == "gpio").unwrap();
        let slices = slice_regions(&bar, gpio).unwrap();
        assert_eq!(slices.len(), 3);
        assert_eq!(slices[0].size, 0xc000);

        let uart = PERIPHERALS.iter().find(|p| p.name == "uart0").unwrap();
        let slices = slice_regions(&bar, uart).unwrap();
        assert_eq!(slices[0].size, 0x100);
        assert_eq!(slices[0].vmo.get_size().unwrap(), u64::from(zx::system_get_page_size()));
    }

    #[fuchsia::test]
    fn check_chip_accepts_c0_only() {
        let bar = zx::Vmo::create(PERIPHERAL_BAR_SIZE).unwrap();
        bar.write(&RP1_C0_CHIP_ID.to_le_bytes(), 0).unwrap();
        assert!(check_chip(&bar).is_ok());

        // RP1_B0_CHIP_ID.
        bar.write(&0x1000_1927u32.to_le_bytes(), 0).unwrap();
        assert!(check_chip(&bar).is_err());
    }
}

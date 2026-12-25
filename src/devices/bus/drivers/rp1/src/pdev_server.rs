// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! `fuchsia.hardware.platform.device` for the RP1 peripherals.
//!
//! Each peripheral gets its register regions as slices of the BAR 1 VMO, and the metadata that the
//! board driver gives it: the metadata `<id>` of the peripheral is the metadata `<offset>/<id>` of
//! the board's platform device, where `<offset>` is the offset in hex of the peripheral's first
//! register region (see the board driver's `Rp1Visitor`).
//!
//! The interrupts are RP1's MSI-X vectors, as edges (see `interrupts`). All the peripherals share
//! RP1's BTI, the PCI function's: RP1's bus masters see system memory at other addresses than the
//! CPU (0x10_0000_0000 for RAM), which a BTI doesn't account for, so their drivers translate the
//! addresses they pin with the `dma-ranges` of their dictionary metadata. Power configuration and
//! board info aren't available.

use crate::interrupts::Interrupts;
use crate::peripherals::Peripheral;
use bind_fuchsia_raspberrypi_platform::{
    BIND_PLATFORM_DEV_PID_RP1, BIND_PLATFORM_DEV_VID_RASPBERRYPI,
};
use fidl_next::{Request, Responder, ServerEnd};
use fidl_next_fuchsia_hardware_platform_device::{self as fpdev, DeviceServerHandler};
use fuchsia_async as fasync;
use log::warn;
use mmio::region::MmioRegion;
use mmio::vmo::VmoMemory;
use std::sync::Arc;
use zx::Status;

/// What the peripherals share.
pub struct Rp1Resources {
    pub interrupts: Interrupts<MmioRegion<VmoMemory>, fidl_fuchsia_hardware_pci::DeviceProxy>,
    /// The BTI of the PCI function.
    pub bti: zx::Bti,
}

/// A register region of a peripheral, as a slice of BAR 1.
pub struct MmioSlice {
    pub vmo: zx::Vmo,
    pub size: u64,
}

/// The resources of a peripheral.
pub struct Resources {
    pub peripheral: &'static Peripheral,
    /// The register regions, in the order of `peripheral.regions`.
    pub mmios: Vec<MmioSlice>,
}

impl Resources {
    fn mmio_index(&self, name: &str) -> Result<usize, Status> {
        if name.is_empty() {
            return Err(Status::INVALID_ARGS);
        }
        self.peripheral.regions.iter().position(|r| r.name == name).ok_or(Status::OUT_OF_RANGE)
    }

    fn irq_index(&self, name: &str) -> Result<usize, Status> {
        if name.is_empty() {
            return Err(Status::INVALID_ARGS);
        }
        self.peripheral.irqs.iter().position(|i| i.name == name).ok_or(Status::OUT_OF_RANGE)
    }

    fn mmio(&self, index: usize) -> Result<fpdev::Mmio, Status> {
        let slice = self.mmios.get(index).ok_or(Status::OUT_OF_RANGE)?;
        let vmo = slice.vmo.duplicate_handle(zx::Rights::SAME_RIGHTS)?;
        Ok(fpdev::Mmio { offset: Some(0), size: Some(slice.size), vmo: Some(vmo) })
    }

    /// Returns the RP1 interrupt source of the interrupt `index`.
    fn irq_source(&self, index: usize) -> Result<u32, Status> {
        Ok(self.peripheral.irqs.get(index).ok_or(Status::OUT_OF_RANGE)?.source)
    }

    fn node_device_info(&self) -> fpdev::NodeDeviceInfo {
        let count = |n: usize| u32::try_from(n).ok();
        fpdev::NodeDeviceInfo {
            vid: Some(BIND_PLATFORM_DEV_VID_RASPBERRYPI),
            pid: Some(BIND_PLATFORM_DEV_PID_RP1),
            did: Some(self.peripheral.did),
            mmio_count: count(self.peripheral.regions.len()),
            irq_count: count(self.peripheral.irqs.len()),
            bti_count: Some(1),
            smc_count: Some(0),
            // The metadata is forwarded from the board's platform device when it's asked for.
            metadata_count: None,
            name: Some(self.peripheral.name.to_string()),
        }
    }
}

/// Serves `fuchsia.hardware.platform.device.Service` for a peripheral.
pub struct PdevService {
    pub resources: Arc<Resources>,
    /// The board's platform device of RP1, with the metadata of the peripherals.
    pub board: fidl_next::Client<fpdev::Device>,
    pub rp1: Arc<Rp1Resources>,
    pub scope: fasync::ScopeHandle,
}

impl fpdev::ServiceHandler for PdevService {
    fn device(&self, server_end: ServerEnd<fpdev::Device>) {
        let server = PdevServer {
            resources: self.resources.clone(),
            board: self.board.clone(),
            rp1: self.rp1.clone(),
        };
        server_end.spawn_on(server, &self.scope);
    }
}

struct PdevServer {
    resources: Arc<Resources>,
    board: fidl_next::Client<fpdev::Device>,
    rp1: Arc<Rp1Resources>,
}

impl PdevServer {
    async fn interrupt(&self, index: Result<usize, Status>) -> Result<zx::Interrupt, Status> {
        let source = self.resources.irq_source(index?)?;
        self.rp1.interrupts.get(source).await.inspect_err(|e| {
            warn!("{}: failed to get RP1 interrupt {source}: {e}", self.resources.peripheral.name)
        })
    }
}

/// Returns the ID in the board's platform device of the metadata `id` of `peripheral`.
pub fn board_metadata_id(peripheral: &Peripheral, id: &str) -> Option<String> {
    peripheral.regions.first().map(|region| format!("{:x}/{id}", region.offset))
}

fn index(id: u32) -> Result<usize, Status> {
    usize::try_from(id).map_err(|_| Status::OUT_OF_RANGE)
}

impl DeviceServerHandler for PdevServer {
    async fn get_mmio_by_id(
        &mut self,
        request: Request<fpdev::device::GetMmioById>,
        responder: Responder<fpdev::device::GetMmioById>,
    ) {
        let result = index(request.payload().index).and_then(|i| self.resources.mmio(i));
        let _ = responder.respond_with(result).await;
    }

    async fn get_mmio_by_name(
        &mut self,
        request: Request<fpdev::device::GetMmioByName>,
        responder: Responder<fpdev::device::GetMmioByName>,
    ) {
        let result = self
            .resources
            .mmio_index(request.payload().name.as_str())
            .and_then(|i| self.resources.mmio(i));
        let _ = responder.respond_with(result).await;
    }

    async fn get_interrupt_by_id(
        &mut self,
        request: Request<fpdev::device::GetInterruptById>,
        responder: Responder<fpdev::device::GetInterruptById>,
    ) {
        let result = self.interrupt(index(request.payload().index)).await;
        // An interrupt handle can't be encoded from a `Result` with `respond_with`.
        let _ = match result {
            Ok(interrupt) => responder.respond(interrupt).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn get_interrupt_by_name(
        &mut self,
        request: Request<fpdev::device::GetInterruptByName>,
        responder: Responder<fpdev::device::GetInterruptByName>,
    ) {
        let result =
            self.interrupt(self.resources.irq_index(request.payload().name.as_str())).await;
        // An interrupt handle can't be encoded from a `Result` with `respond_with`.
        let _ = match result {
            Ok(interrupt) => responder.respond(interrupt).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn get_bti_by_id(
        &mut self,
        request: Request<fpdev::device::GetBtiById>,
        responder: Responder<fpdev::device::GetBtiById>,
    ) {
        let result = match request.payload().index {
            0 => self.rp1.bti.duplicate_handle(zx::Rights::SAME_RIGHTS),
            _ => Err(Status::OUT_OF_RANGE),
        };
        // A BTI handle can't be encoded from a `Result` with `respond_with`.
        let _ = match result {
            Ok(bti) => responder.respond(bti).await,
            Err(status) => responder.respond_err(status).await,
        };
    }

    async fn get_bti_by_name(
        &mut self,
        _request: Request<fpdev::device::GetBtiByName>,
        responder: Responder<fpdev::device::GetBtiByName>,
    ) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn get_smc_by_id(
        &mut self,
        _request: Request<fpdev::device::GetSmcById>,
        responder: Responder<fpdev::device::GetSmcById>,
    ) {
        let _ = responder.respond_err(Status::OUT_OF_RANGE).await;
    }

    async fn get_smc_by_name(
        &mut self,
        _request: Request<fpdev::device::GetSmcByName>,
        responder: Responder<fpdev::device::GetSmcByName>,
    ) {
        let _ = responder.respond_err(Status::OUT_OF_RANGE).await;
    }

    async fn get_power_configuration(
        &mut self,
        responder: Responder<fpdev::device::GetPowerConfiguration>,
    ) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn get_node_device_info(
        &mut self,
        responder: Responder<fpdev::device::GetNodeDeviceInfo>,
    ) {
        let _ = responder.respond(self.resources.node_device_info()).await;
    }

    async fn get_board_info(&mut self, responder: Responder<fpdev::device::GetBoardInfo>) {
        let _ = responder.respond_err(Status::NOT_SUPPORTED).await;
    }

    async fn get_metadata(
        &mut self,
        request: Request<fpdev::device::GetMetadata>,
        responder: Responder<fpdev::device::GetMetadata>,
    ) {
        let payload = request.payload();
        let id = payload.id.as_str();
        let Some(board_id) = board_metadata_id(self.resources.peripheral, id) else {
            let _ = responder.respond_err(Status::NOT_FOUND).await;
            return;
        };
        let result = match self.board.get_metadata(board_id.as_str()).await {
            Ok(result) => result.map(|response| response.metadata),
            Err(e) => {
                warn!(
                    "{}: failed to get metadata {id} from the board: {e}",
                    self.resources.peripheral.name
                );
                Err(Status::INTERNAL)
            }
        };
        let _ = match result {
            Ok(metadata) => responder.respond(metadata).await,
            Err(status) => responder.respond_err(status).await,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::PERIPHERALS;

    fn resources(name: &str) -> Resources {
        let peripheral = PERIPHERALS.iter().find(|p| p.name == name).unwrap();
        let mmios = peripheral
            .regions
            .iter()
            .map(|r| MmioSlice { vmo: zx::Vmo::create(r.size).unwrap(), size: r.size })
            .collect();
        Resources { peripheral, mmios }
    }

    #[fuchsia::test]
    fn mmio_by_name() {
        let gpio = resources("gpio");
        assert_eq!(gpio.mmio_index("gpio"), Ok(0));
        assert_eq!(gpio.mmio_index("pads"), Ok(2));
        assert_eq!(gpio.mmio_index("missing"), Err(Status::OUT_OF_RANGE));
        assert_eq!(gpio.mmio_index(""), Err(Status::INVALID_ARGS));
    }

    #[fuchsia::test]
    fn mmio() {
        let gpio = resources("gpio");
        let mmio = gpio.mmio(1).unwrap();
        assert_eq!(mmio.offset, Some(0));
        assert_eq!(mmio.size, Some(0xc000));
        assert!(mmio.vmo.is_some());
        assert_eq!(gpio.mmio(3).err(), Some(Status::OUT_OF_RANGE));
    }

    #[fuchsia::test]
    fn irq_sources() {
        let gpio = resources("gpio");
        assert_eq!(gpio.irq_index("bank2"), Ok(2));
        assert_eq!(gpio.irq_source(2), Ok(2));
        assert_eq!(gpio.irq_source(3), Err(Status::OUT_OF_RANGE));
        assert_eq!(gpio.node_device_info().irq_count, Some(3));
        assert_eq!(resources("ethernet").irq_source(0), Ok(6));
    }

    #[fuchsia::test]
    fn board_metadata_id_is_prefixed_with_the_offset() {
        let clocks = PERIPHERALS.iter().find(|p| p.name == "clocks").unwrap();
        assert_eq!(
            board_metadata_id(clocks, "fuchsia.hardware.clockimpl.InitMetadata").as_deref(),
            Some("18000/fuchsia.hardware.clockimpl.InitMetadata")
        );
    }

    #[fuchsia::test]
    fn node_device_info() {
        let uart = resources("uart3");
        let info = uart.node_device_info();
        assert_eq!(info.vid, Some(BIND_PLATFORM_DEV_VID_RASPBERRYPI));
        assert_eq!(info.pid, Some(BIND_PLATFORM_DEV_PID_RP1));
        assert_eq!(
            info.did,
            Some(bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_DID_RP1_UART)
        );
        assert_eq!(info.mmio_count, Some(1));
        assert_eq!(info.name.as_deref(), Some("uart3"));
    }
}

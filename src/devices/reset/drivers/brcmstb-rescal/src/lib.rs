// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Broadcom PCIe/SATA resistor calibration (brcm,bcm7216-pcie-sata-rescal).
//!
//! The devicetree describes it as a reset controller with a single line (`#reset-cells = <0>`, so
//! the line is 0). Resetting the line runs the calibration, which the PCIe and SATA controllers need
//! before they are brought up. The calibration can only be run, so the line only supports `Toggle`.
//! The board driver passes the registers (MMIO 0) and the line, if the board uses it
//! (`fuchsia.hardware.reset.Metadata`).

mod registers;

use fdf_component::{Driver, DriverContext, DriverError, Node, driver_register};
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use fuchsia_sync::Mutex;
use futures::StreamExt;
use log::error;
use mmio::Mmio;
use pdev::{PdevExt, PlatformDevice};
use reset_controller::{Lines, PublishedLines, ResetController, ToggleKind};
use std::sync::Arc;
use zx::Status;

use crate::registers::RescalRegs;

/// The only line of the controller.
const LINE: u32 = 0;

struct BrcmstbRescal {
    _node: Node,
    _lines: PublishedLines,
    _scope: fasync::Scope,
}

driver_register!(BrcmstbRescal);

impl Driver for BrcmstbRescal {
    const NAME: &str = "brcmstb-rescal";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let node = context.take_node()?;
        let pdev = context.connect_to_pdev()?;

        let mmio = pdev
            .map_mmio_by_id(0)
            .await
            .inspect_err(|e| error!("Failed to map the calibration registers: {e}"))?;
        let lines = Lines::from_pdev(&pdev).await?;
        let controller = Arc::new(Controller::new(mmio));

        let scope = fasync::Scope::new_with_name(Self::NAME);
        let mut outgoing = ServiceFs::new();
        let published =
            reset_controller::publish(&node, &mut outgoing, scope.to_handle(), controller, &lines)
                .await?;

        context.serve_outgoing(&mut outgoing)?;
        scope.spawn(outgoing.collect());

        Ok(Self { _node: node, _lines: published, _scope: scope })
    }

    async fn stop(self) {}
}

/// How often the status is polled during the calibration.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_micros(100);
/// How long the calibration may take.
const CALIBRATION_TIMEOUT: zx::MonotonicDuration = zx::MonotonicDuration::from_millis(1);

struct Controller<M> {
    regs: Mutex<RescalRegs<M>>,
}

impl<M: Mmio> Controller<M> {
    fn new(mmio: M) -> Self {
        Self { regs: Mutex::new(RescalRegs::new(mmio)) }
    }

    /// Runs the calibration, as Linux does (`reset-brcmstb-rescal.c`). It blocks until the
    /// calibration is done, at most `CALIBRATION_TIMEOUT`.
    fn calibrate(&self) -> Result<(), Status> {
        let mut regs = self.regs.lock();
        regs.start_mut().update(|start| start.set_start(true));
        if !regs.start().read().start() {
            error!("Failed to start the calibration");
            return Err(Status::IO);
        }

        let deadline = zx::MonotonicInstant::after(CALIBRATION_TIMEOUT);
        while !regs.status().read().done() {
            if zx::MonotonicInstant::get() >= deadline {
                // Like Linux, leave the calibration started: the next one restarts it.
                error!("The calibration timed out");
                return Err(Status::TIMED_OUT);
            }
            std::thread::sleep(POLL_INTERVAL);
        }

        regs.start_mut().update(|start| start.set_start(false));
        Ok(())
    }
}

impl<M: Mmio + Send + 'static> ResetController for Controller<M> {
    fn has_line(&self, line: u32) -> bool {
        line == LINE
    }

    fn toggle_kind(&self, _line: u32) -> ToggleKind {
        ToggleKind::Pulse
    }

    fn assert(&self, _line: u32) -> Result<(), Status> {
        Err(Status::NOT_SUPPORTED)
    }

    fn deassert(&self, _line: u32) -> Result<(), Status> {
        Err(Status::NOT_SUPPORTED)
    }

    fn is_asserted(&self, _line: u32) -> Result<bool, Status> {
        // The calibration doesn't hold anything in reset.
        Ok(false)
    }

    fn pulse(&self, _line: u32) -> Result<(), Status> {
        self.calibrate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::{RescalStart, RescalStatus};
    use mmio::Register;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    const REGISTERS_SIZE: usize = 0x10;

    fn controller() -> Controller<MmioRegion<VmoMemory>> {
        let vmo = zx::Vmo::create(REGISTERS_SIZE as u64).unwrap();
        Controller::new(VmoMapping::map(0, REGISTERS_SIZE, vmo).unwrap())
    }

    /// Sets the done bit (bit 0), as the hardware does at the end of the calibration. The register
    /// is read-only to the driver.
    fn set_done(controller: &Controller<MmioRegion<VmoMemory>>) {
        controller.regs.lock().mmio.store32(RescalStatus::OFFSET, 1);
        assert!(controller.regs.lock().status().read().done());
    }

    #[fuchsia::test]
    fn calibrates() {
        let controller = controller();
        // The other bits of the start register are kept.
        controller.regs.lock().start_mut().write(RescalStart(0x8000_0000));
        set_done(&controller);

        assert_eq!(controller.pulse(LINE), Ok(()));
        assert_eq!(controller.regs.lock().start().read(), RescalStart(0x8000_0000));
    }

    #[fuchsia::test]
    fn times_out() {
        let controller = controller();

        assert_eq!(controller.pulse(LINE), Err(Status::TIMED_OUT));
        assert!(controller.regs.lock().start().read().start());
    }

    #[fuchsia::test]
    fn only_toggles_line_0() {
        let controller = controller();
        assert!(controller.has_line(0));
        assert!(!controller.has_line(1));
        assert_eq!(controller.toggle_kind(0), ToggleKind::Pulse);
        assert_eq!(controller.assert(0), Err(Status::NOT_SUPPORTED));
        assert_eq!(controller.deassert(0), Err(Status::NOT_SUPPORTED));
        assert_eq!(controller.is_asserted(0), Ok(false));
    }
}

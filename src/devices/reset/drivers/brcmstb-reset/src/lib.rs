// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Broadcom STB reset controller (brcm,brcmstb-reset).
//!
//! The controller has banks of 32 reset lines. Line `N` is bit `N % 32` of bank `N / 32`, as in the
//! devicetree reset specifiers. The board driver passes the registers (MMIO 0) and the lines that
//! the board uses (`fuchsia.hardware.reset.Metadata`).

mod registers;

use bitfield::{Bit, BitMut};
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

use crate::registers::{BANK_SIZE, LINES_PER_BANK, MAX_BANKS, ResetRegs, SwInitClear, SwInitSet};

/// How long `Toggle` keeps a line asserted. Linux doesn't toggle these lines (the consumers assert
/// and deassert them), so it only has to be long enough for the assertion to reach the block.
const TOGGLE_DURATION: zx::MonotonicDuration = zx::MonotonicDuration::from_micros(10);
/// How long a block takes to come out of reset once its line is deasserted. Linux waits 100-200 us:
/// it's typically 14 us at worst, with some slack.
const DEASSERT_DELAY: std::time::Duration = std::time::Duration::from_micros(100);

struct BrcmstbReset {
    _node: Node,
    _lines: PublishedLines,
    _scope: fasync::Scope,
}

driver_register!(BrcmstbReset);

impl Driver for BrcmstbReset {
    const NAME: &str = "brcmstb-reset";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let node = context.take_node()?;
        let pdev = context.connect_to_pdev()?;

        let mmio = pdev
            .map_mmio_by_id(0)
            .await
            .inspect_err(|e| error!("Failed to map the reset registers: {e}"))?;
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

/// The bank and bit of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LineLocation {
    bank: usize,
    bit: usize,
}

struct Controller<M> {
    regs: Mutex<ResetRegs<M>>,
    banks: usize,
}

impl<M: Mmio> Controller<M> {
    fn new(mmio: M) -> Self {
        let banks = (mmio.len() / BANK_SIZE).min(MAX_BANKS);
        Self { regs: Mutex::new(ResetRegs::new(mmio)), banks }
    }

    /// Returns where `line` is, or `NOT_FOUND` if the controller doesn't have it.
    fn locate(&self, line: u32) -> Result<LineLocation, Status> {
        let bank = usize::try_from(line / LINES_PER_BANK).map_err(|_| Status::NOT_FOUND)?;
        if bank >= self.banks {
            return Err(Status::NOT_FOUND);
        }
        let bit = usize::try_from(line % LINES_PER_BANK).map_err(|_| Status::NOT_FOUND)?;
        Ok(LineLocation { bank, bit })
    }
}

impl<M: Mmio + Send + 'static> ResetController for Controller<M> {
    fn has_line(&self, line: u32) -> bool {
        self.locate(line).is_ok()
    }

    fn toggle_kind(&self, _line: u32) -> ToggleKind {
        ToggleKind::AssertDeassert { default_duration: TOGGLE_DURATION }
    }

    fn assert(&self, line: u32) -> Result<(), Status> {
        let LineLocation { bank, bit } = self.locate(line)?;
        let mut set = SwInitSet::default();
        set.set_bit(bit, true);
        self.regs.lock().set_mut().write(bank, set);
        Ok(())
    }

    fn deassert(&self, line: u32) -> Result<(), Status> {
        let LineLocation { bank, bit } = self.locate(line)?;
        let mut clear = SwInitClear::default();
        clear.set_bit(bit, true);
        self.regs.lock().clear_mut().write(bank, clear);
        std::thread::sleep(DEASSERT_DELAY);
        Ok(())
    }

    fn is_asserted(&self, line: u32) -> Result<bool, Status> {
        let LineLocation { bank, bit } = self.locate(line)?;
        Ok(self.regs.lock().status().read(bank).bit(bit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::SwInitStatus;
    use mmio::IndexedRegister;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    /// Returns a controller with zeroed registers of `size` bytes.
    fn controller(size: usize) -> Controller<MmioRegion<VmoMemory>> {
        let vmo = zx::Vmo::create(size as u64).unwrap();
        Controller::new(VmoMapping::map(0, size, vmo).unwrap())
    }

    /// Returns the last value written to the write-only register `R` of `bank`.
    fn written<R: IndexedRegister<Value = u32>>(
        controller: &Controller<MmioRegion<VmoMemory>>,
        bank: usize,
    ) -> u32 {
        controller.regs.lock().mmio.load32(R::BASE_OFFSET + bank * R::STRIDE)
    }

    #[fuchsia::test]
    fn lines_of_banks() {
        assert!(!controller(BANK_SIZE - 4).has_line(0));
        let one_bank = controller(BANK_SIZE);
        assert!(one_bank.has_line(31));
        assert!(!one_bank.has_line(32));
        // The BCM2712 controller.
        let bcm2712 = controller(0x30);
        assert!(bcm2712.has_line(63));
        assert!(!bcm2712.has_line(64));
        assert!(!bcm2712.has_line(u32::MAX));
    }

    #[fuchsia::test]
    fn asserts_and_deasserts() {
        let controller = controller(0x30);

        // The PCIe2 bridge: bit 12 of bank 1.
        assert_eq!(controller.assert(0x2c), Ok(()));
        assert_eq!(written::<SwInitSet>(&controller, 1), 1 << 12);
        assert_eq!(written::<SwInitClear>(&controller, 1), 0);

        assert_eq!(controller.deassert(0x2c), Ok(()));
        assert_eq!(written::<SwInitClear>(&controller, 1), 1 << 12);

        // Bank 0 is left alone.
        assert_eq!(written::<SwInitSet>(&controller, 0), 0);
        assert_eq!(written::<SwInitClear>(&controller, 0), 0);
    }

    #[fuchsia::test]
    fn reads_status() {
        let controller = controller(0x30);
        // The hardware sets the bits of the asserted lines: bit 12 of bank 1.
        controller
            .regs
            .lock()
            .mmio
            .store32(SwInitStatus::BASE_OFFSET + SwInitStatus::STRIDE, 1 << 12);

        assert_eq!(controller.is_asserted(0x2c), Ok(true));
        assert_eq!(controller.is_asserted(0x2d), Ok(false));
        assert_eq!(controller.is_asserted(0xc), Ok(false));
    }

    #[fuchsia::test]
    fn rejects_missing_lines() {
        let controller = controller(0x30);
        assert_eq!(controller.assert(64), Err(Status::NOT_FOUND));
        assert_eq!(controller.deassert(64), Err(Status::NOT_FOUND));
        assert_eq!(controller.is_asserted(64), Err(Status::NOT_FOUND));
    }
}

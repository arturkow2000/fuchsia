// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The interrupts of the peripherals: each RP1 interrupt source has the MSI-X vector of the same
//! number, which the PCIe controller turns into an interrupt (see brcmstb-pcie).
//!
//! Unlike Linux, which enables `IACK_EN` for the level interrupts and writes `IACK` once their
//! handler is done (`rp1_chained_handle_irq`), every vector is an edge: RP1 sends the MSI on the
//! rising edges of the source. Only this driver can write `IACK`, and it doesn't know when the
//! peripheral's driver is done. So a driver of a level interrupt has to handle its interrupt
//! until its status is clear, which lowers the source, before it acks the interrupt.

use crate::registers::{IRQ_COUNT, MsixCfgClr, MsixCfgSet, PcieApbsRegs};
use futures::lock::Mutex;
use log::{error, info};
use mmio::Mmio;
use zx::Status;

/// Maps the interrupt of an MSI-X vector.
pub trait MapInterrupt {
    fn map_interrupt(&self, vector: u32) -> impl Future<Output = Result<zx::Interrupt, Status>>;
}

impl MapInterrupt for fidl_fuchsia_hardware_pci::DeviceProxy {
    async fn map_interrupt(&self, vector: u32) -> Result<zx::Interrupt, Status> {
        fidl_fuchsia_hardware_pci::DeviceProxy::map_interrupt(self, vector)
            .await
            .map_err(|e| {
                error!("Failed to map MSI-X vector {vector}: {e}");
                Status::INTERNAL
            })?
            .map_err(Status::err_from_raw)
    }
}

struct State<M> {
    regs: PcieApbsRegs<M>,
    /// The interrupt of each source, once a peripheral asked for it.
    mapped: Vec<Option<zx::Interrupt>>,
}

/// The interrupts of the RP1 interrupt sources.
pub struct Interrupts<M, P> {
    pci: P,
    state: Mutex<State<M>>,
}

impl<M: Mmio, P: MapInterrupt> Interrupts<M, P> {
    pub fn new(pci: P, regs: PcieApbsRegs<M>) -> Self {
        let mapped = (0..IRQ_COUNT).map(|_| None).collect();
        Self { pci, state: Mutex::new(State { regs, mapped }) }
    }

    /// Returns the interrupt of `source`. The first time, maps its vector and enables it, as an
    /// edge (`rp1_irq_set_type` and `rp1_irq_activate`).
    pub async fn get(&self, source: u32) -> Result<zx::Interrupt, Status> {
        let index = usize::try_from(source).map_err(|_| Status::OUT_OF_RANGE)?;
        let mut state = self.state.lock().await;
        let slot = state.mapped.get(index).ok_or(Status::OUT_OF_RANGE)?;
        if let Some(interrupt) = slot {
            return interrupt.duplicate_handle(zx::Rights::SAME_RIGHTS);
        }

        let interrupt = self.pci.map_interrupt(source).await?;
        let duplicate = interrupt.duplicate_handle(zx::Rights::SAME_RIGHTS)?;
        let mut clr = MsixCfgClr::default();
        clr.set_iack_en(true);
        state.regs.msix_cfg_clr_mut().write(index, clr);
        let mut set = MsixCfgSet::default();
        set.set_enable(true);
        state.regs.msix_cfg_set_mut().write(index, set);
        state.mapped[index] = Some(interrupt);
        info!("Enabled RP1 interrupt {source}");
        Ok(duplicate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::PCIE_APBS_SIZE;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};
    use std::cell::Cell;

    /// Hands out virtual interrupts, and counts them.
    #[derive(Default)]
    struct FakePci {
        mapped: Cell<u32>,
    }

    impl MapInterrupt for FakePci {
        async fn map_interrupt(&self, _vector: u32) -> Result<zx::Interrupt, Status> {
            self.mapped.set(self.mapped.get() + 1);
            zx::VirtualInterrupt::create_virtual()
                .map(|i| zx::Interrupt::from(zx::NullableHandle::from(i)))
        }
    }

    fn interrupts() -> Interrupts<MmioRegion<VmoMemory>, FakePci> {
        let vmo = zx::Vmo::create(PCIE_APBS_SIZE as u64).unwrap();
        let mmio =
            VmoMapping::map_with_cache_policy(0, PCIE_APBS_SIZE, vmo, zx::CachePolicy::Cached)
                .unwrap();
        Interrupts::new(FakePci::default(), PcieApbsRegs::new(mmio))
    }

    #[fuchsia::test]
    async fn maps_and_enables_once() {
        let interrupts = interrupts();
        interrupts.get(6).await.unwrap();
        interrupts.get(6).await.unwrap();
        assert_eq!(interrupts.pci.mapped.get(), 1);

        // The fake registers have no SET/CLR aliases: check what was written to them.
        let state = interrupts.state.lock().await;
        let mmio = &state.regs.mmio;
        assert_eq!(mmio.load32(0x808 + 4 * 6), 1 << 0);
        assert_eq!(mmio.load32(0xc08 + 4 * 6), 1 << 3);
        assert_eq!(mmio.load32(0x808 + 4 * 7), 0);
    }

    #[fuchsia::test]
    async fn out_of_range() {
        let interrupts = interrupts();
        assert_eq!(interrupts.get(IRQ_COUNT).await.err(), Some(Status::OUT_OF_RANGE));
        assert_eq!(interrupts.pci.mapped.get(), 0);
    }
}

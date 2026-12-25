// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Clause 22 MDIO through the GEM's PHY maintenance register, as Linux's `macb_mdio_read_c22` and
//! `macb_mdio_write_c22` do.

use fuchsia_async as fasync;
use log::error;
use mmio::{Mmio, Register};
use zx::Status;

use crate::registers::{GemRegs, MAN_CODE, MAN_READ, MAN_SOF_C22, MAN_WRITE, Man};

/// How long an MDIO frame may take (`MACB_MDIO_TIMEOUT` in Linux).
const MDIO_TIMEOUT: zx::MonotonicDuration = zx::MonotonicDuration::from_seconds(1);

/// The highest PHY address and register number in a clause 22 frame.
const C22_MAX: u8 = 0x1f;

/// Clause 22 PHY registers (`include/uapi/linux/mii.h`).
pub const MII_PHYSID1: u8 = 0x02;
pub const MII_PHYSID2: u8 = 0x03;

/// Waits for the PHY management logic to go idle (`macb_mdio_wait_for_idle`).
async fn wait_for_idle<M: Mmio>(regs: &GemRegs<M>) -> Result<(), Status> {
    let deadline = zx::MonotonicInstant::after(MDIO_TIMEOUT);
    loop {
        if regs.nsr().read().idle() {
            return Ok(());
        }
        if zx::MonotonicInstant::get() >= deadline {
            error!("MDIO timed out");
            return Err(Status::TIMED_OUT);
        }
        fasync::yield_now().await;
    }
}

fn frame(phy: u8, reg: u8, rw: u8, data: u16) -> Result<Man, Status> {
    if phy > C22_MAX || reg > C22_MAX {
        return Err(Status::INVALID_ARGS);
    }
    let mut man = Man::from_raw(0);
    man.set_sof(MAN_SOF_C22);
    man.set_rw(rw);
    man.set_phya(phy);
    man.set_rega(reg);
    man.set_code(MAN_CODE);
    man.set_data(data);
    Ok(man)
}

/// Reads register `reg` of the PHY at address `phy`.
pub async fn read<M: Mmio>(regs: &mut GemRegs<M>, phy: u8, reg: u8) -> Result<u16, Status> {
    let man = frame(phy, reg, MAN_READ, 0)?;
    wait_for_idle(regs).await?;
    regs.man_mut().write(man);
    wait_for_idle(regs).await?;
    Ok(regs.man().read().data())
}

/// Writes `value` to register `reg` of the PHY at address `phy`.
pub async fn write<M: Mmio>(
    regs: &mut GemRegs<M>,
    phy: u8,
    reg: u8,
    value: u16,
) -> Result<(), Status> {
    let man = frame(phy, reg, MAN_WRITE, value)?;
    wait_for_idle(regs).await?;
    regs.man_mut().write(man);
    wait_for_idle(regs).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::CONTROLLER_SIZE;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    const NSR: usize = 0x8;
    const MAN: usize = 0x34;
    const NSR_IDLE: u32 = 1 << 2;

    fn regs() -> GemRegs<MmioRegion<VmoMemory>> {
        let vmo = zx::Vmo::create(CONTROLLER_SIZE as u64).unwrap();
        let mmio =
            VmoMapping::map_with_cache_policy(0, CONTROLLER_SIZE, vmo, zx::CachePolicy::Cached)
                .unwrap();
        GemRegs::new(mmio)
    }

    #[fuchsia::test]
    async fn read_frame() {
        let mut regs = regs();
        regs.mmio.store32(NSR, NSR_IDLE);
        // The fake hardware keeps what was written, so the data read back is the frame's.
        let data = read(&mut regs, 1, MII_PHYSID1).await.unwrap();
        assert_eq!(data, 0);
        // SOF 01, RW 10, PHYA 1, REGA 2, CODE 10, as Linux's MACB_MAN_C22_FRAME.
        assert_eq!(regs.mmio.load32(MAN), 0x608a_0000);
    }

    #[fuchsia::test]
    async fn write_frame() {
        let mut regs = regs();
        regs.mmio.store32(NSR, NSR_IDLE);
        write(&mut regs, 1, 0, 0x1140).await.unwrap();
        assert_eq!(regs.mmio.load32(MAN), 0x5082_1140);
        assert_eq!(regs.man().read().to_raw(), 0x5082_1140);
    }

    #[fuchsia::test]
    async fn bad_address() {
        let mut regs = regs();
        regs.mmio.store32(NSR, NSR_IDLE);
        assert_eq!(read(&mut regs, 32, 0).await, Err(Status::INVALID_ARGS));
        assert_eq!(write(&mut regs, 0, 32, 0).await, Err(Status::INVALID_ARGS));
    }

    #[fuchsia::test]
    async fn timeout() {
        let mut regs = regs();
        assert_eq!(read(&mut regs, 1, 0).await, Err(Status::TIMED_OUT));
    }
}

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the RP1 sysinfo block, at the start of BAR 1 (`SYSINFO` in Linux's
//! `drivers/mfd/rp1.c`).

use mmio::{register, register_block};

/// The chip ID of RP1 C0, the silicon on the Raspberry Pi 5 (`RP1_C0_CHIP_ID`).
pub const RP1_C0_CHIP_ID: u32 = 0x2000_1927;

/// The size of the sysinfo block that the driver maps.
pub const SYSINFO_SIZE: usize = 0x8;

register! {
    #[register(offset = 0x0, mode = RO)]
    /// The chip ID (`SYSINFO_CHIP_ID`), compared as a whole against the known IDs.
    pub struct ChipId(u32);

    #[register(offset = 0x4, mode = RO)]
    /// What the chip is (`SYSINFO_PLATFORM`).
    pub struct Platform(u32) {
        pub bool, asic, _: 1;
        pub bool, fpga, _: 0;
    }
}

register_block! {
    pub struct SysinfoRegs<M> {
        pub chip_id: ChipId,
        pub platform: Platform,
    }
}

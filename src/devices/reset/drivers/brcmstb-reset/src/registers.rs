// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the Broadcom STB reset controller.
//!
//! The controller is split into banks of 32 lines, each with its own set of registers. The layout
//! follows Linux's `drivers/reset/reset-brcmstb.c` (`SW_INIT_*`). Each register holds one bit per
//! line of its bank, which is accessed with `bitfield::{Bit, BitMut}`.

use mmio::{register, register_block};

/// The distance in bytes between the registers of two consecutive banks (`SW_INIT_BANK_SIZE`). A
/// bank has more registers than the driver uses.
pub const BANK_SIZE: usize = 0x18;

/// The maximum number of banks the driver supports. The actual number is given by the size of the
/// MMIO region.
pub const MAX_BANKS: usize = 8;

/// The number of lines in a bank.
pub const LINES_PER_BANK: u32 = 32;

register! {
    #[indexed_register(offset = 0x0, stride = BANK_SIZE, count = MAX_BANKS, mode = WO)]
    /// Assert (`SW_INIT_SET`): writing a set bit asserts the line, a clear bit has no effect.
    pub struct SwInitSet(u32);

    #[indexed_register(offset = 0x4, stride = BANK_SIZE, count = MAX_BANKS, mode = WO)]
    /// Deassert (`SW_INIT_CLEAR`): writing a set bit deasserts the line, a clear bit has no effect.
    pub struct SwInitClear(u32);

    #[indexed_register(offset = 0x8, stride = BANK_SIZE, count = MAX_BANKS, mode = RO)]
    /// Line state (`SW_INIT_STATUS`): set while the line is asserted.
    pub struct SwInitStatus(u32);
}

register_block! {
    pub struct ResetRegs<M> {
        pub set: SwInitSet,
        pub clear: SwInitClear,
        pub status: SwInitStatus,
    }
}

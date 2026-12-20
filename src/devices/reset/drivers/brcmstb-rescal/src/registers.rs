// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the Broadcom PCIe/SATA resistor calibration.
//!
//! The layout follows Linux's `drivers/reset/reset-brcmstb-rescal.c` (`BRCM_RESCAL_*`).

use mmio::{register, register_block};

register! {
    #[register(offset = 0x0, mode = RW)]
    /// Calibration start (`BRCM_RESCAL_START`).
    pub struct RescalStart(u32) {
        // Set to run the calibration.
        pub bool, start, set_start: 0;
    }

    #[register(offset = 0x8, mode = RO)]
    /// Calibration status (`BRCM_RESCAL_STATUS`).
    pub struct RescalStatus(u32) {
        // Set once the calibration is done.
        pub bool, done, _: 0;
    }
}

register_block! {
    pub struct RescalRegs<M> {
        pub start: RescalStart,
        pub status: RescalStatus,
    }
}

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of RP1 that the driver uses, in BAR 1, from Linux's `drivers/mfd/rp1.c`: the sysinfo
//! block (`SYSINFO`) and the configuration of the MSI-X vectors (`PCIE_APBS`).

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

/// The offset in BAR 1 of the PCIe APB registers, with the configuration of the MSI-X vectors
/// (`RP1_PCIE_APBS_BASE`).
pub const PCIE_APBS_OFFSET: u64 = 0x10_8000;

/// The size of the PCIe APB registers that the driver maps.
pub const PCIE_APBS_SIZE: usize = 0x1000;

/// The number of RP1 interrupt sources, each with the MSI-X vector of the same number
/// (`RP1_INT_END`).
pub const IRQ_COUNT: u32 = 61;

register! {
    #[indexed_register(offset = 0x8, stride = 4, count = 61, mode = RO)]
    /// The configuration of the MSI-X vector of an interrupt source (`MSIX_CFG`).
    pub struct MsixCfg(u32) {
        /// Send the MSI (`MSIX_CFG_ENABLE`).
        pub bool, enable, _: 0;
        /// Resend the MSI on `IACK` while the source is asserted, for a level interrupt
        /// (`MSIX_CFG_IACK_EN`). Clear, the MSI is sent on the rising edges of the source.
        pub bool, iack_en, _: 3;
    }

    #[indexed_register(offset = 0x808, stride = 4, count = 61, mode = WO)]
    /// Sets the bits written of `MSIX_CFG` (its `REG_SET` alias).
    pub struct MsixCfgSet(u32) {
        pub bool, _, set_enable: 0;
        pub bool, _, set_iack_en: 3;
    }

    #[indexed_register(offset = 0xc08, stride = 4, count = 61, mode = WO)]
    /// Clears the bits written of `MSIX_CFG` (its `REG_CLR` alias).
    pub struct MsixCfgClr(u32) {
        pub bool, _, set_enable: 0;
        pub bool, _, set_iack_en: 3;
    }
}

register_block! {
    pub struct PcieApbsRegs<M> {
        pub msix_cfg: MsixCfg,
        pub msix_cfg_set: MsixCfgSet,
        pub msix_cfg_clr: MsixCfgClr,
    }
}

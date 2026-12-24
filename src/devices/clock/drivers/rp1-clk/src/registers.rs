// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the RP1 clock controller (`clocks` in RP1's peripheral address space).
//!
//! The layout follows Linux's `drivers/clk/clk-rp1.c`. The controller has:
//!
//! * The output enables of the general purpose clocks, at offset 0 (`GPCLK_OE_CTRL`).
//! * The main clock generators, 16 bytes apart starting at `CLK_SYS_CTRL` (`CLK_*`).
//! * The video clock generators, laid out the same way at `VIDEO_CLOCKS_OFFSET` (`VIDEO_CLK_*`).
//! * Three PLLs, 16 KiB apart starting at `PLL_SYS_CS` (`PLL_*`).
//! * Eight frequency counters, 32 bytes apart starting at `FC0_REF_KHZ` (`FC0_*`).
//!
//! The registers of a clock generator, a PLL or a frequency counter are defined relative to the
//! start of their block, so one definition serves every instance. The driver places a block at
//! the offset of the instance.
//!
//! Where Linux doesn't give the width of a field, the field spans the whole register, as Linux
//! reads and writes it.

use mmio::{register, register_block};

/// The size in bytes of the clock controller's registers (the `reg` of `clocks@18000` in the
/// devicetree).
pub const CONTROLLER_SIZE: usize = 0x10038;

/// The number of general purpose clocks with an output enable in [`GpclkOeCtrl`].
pub const GPCLK_COUNT: usize = 6;

/// The offset of the first video clock generator (`VIDEO_CLOCKS_OFFSET`).
pub const VIDEO_CLOCKS_OFFSET: usize = 0x4000;

/// The offset of the first PLL (`PLL_SYS_CS`).
pub const PLLS_OFFSET: usize = 0x8000;

/// The distance in bytes between the registers of two consecutive PLLs.
pub const PLL_STRIDE: usize = 0x4000;

/// The offset of the secondary divider of a PLL, relative to the PLL (`PLL_*_SEC`).
pub const PLL_SEC_OFFSET: usize = 0x14;

/// The offset of the tertiary divider of a PLL, relative to the PLL (`PLL_AUDIO_TERN`). Only the
/// audio PLL has one.
pub const PLL_TERN_OFFSET: usize = 0x18;

/// The offset of the first frequency counter (`FC0_REF_KHZ`).
pub const FCS_OFFSET: usize = 0x21c;

/// The distance in bytes between the registers of two consecutive frequency counters (`FC_SIZE`).
pub const FC_STRIDE: usize = 0x20;

/// The number of frequency counters (`FC_COUNT`).
pub const FC_COUNT: usize = 8;

/// The value of [`GenCtrl::src`] that selects the auxiliary mux (`AUX_SEL`).
pub const SRC_AUX: u8 = 1;

/// The number of fractional bits of a clock generator divider (`CLK_DIV_FRAC_BITS`).
pub const GEN_DIV_FRAC_BITS: u32 = 16;

register_block! {
    /// The registers at the start of the controller.
    pub struct ControllerRegs<M> {
        pub gpclk_oe_ctrl: GpclkOeCtrl,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// The output enables of the general purpose clocks `clk_gp0` to `clk_gp5` (`GPCLK_OE_CTRL`).
    pub struct GpclkOeCtrl(u32) {
        pub bool, enabled, set_enabled: 0, 0, GPCLK_COUNT;
    }
}

register_block! {
    /// The registers of a clock generator, relative to its `CTRL` register.
    pub struct GenRegs<M> {
        pub ctrl: GenCtrl,
        pub div_int: GenDivInt,
        pub div_frac: GenDivFrac,
        pub sel: GenSel,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// Control (`CLK_*_CTRL`).
    pub struct GenCtrl(u32) {
        /// Whether the clock runs (`CLK_CTRL_ENABLE`).
        pub bool, enable, set_enable: 11;
        /// The input of the auxiliary mux (`CLK_CTRL_AUXSRC`).
        pub u8, auxsrc, set_auxsrc: 9, 5;
        /// The input of the glitchless mux. Only some clocks have it, and not all of its bits
        /// exist: see `GenDesc::src_mask`.
        pub u8, src, set_src: 1, 0;
    }

    #[register(offset = 0x4, mode = RW)]
    /// Integer part of the divider (`CLK_*_DIV_INT`). 0 divides by 2^16.
    pub struct GenDivInt(u32) {
        pub u32, div_int, set_div_int: 23, 0;
    }

    #[register(offset = 0x8, mode = RW)]
    /// Fractional part of the divider, in 1/2^16 (`CLK_*_DIV_FRAC`). Only some clocks have it.
    pub struct GenDivFrac(u32) {
        pub u16, div_frac, set_div_frac: 31, 16;
    }

    #[register(offset = 0xc, mode = RO)]
    /// The selected input of the glitchless mux, one-hot; 0 while switching (`CLK_*_SEL`).
    pub struct GenSel(u32) {
        pub u32, selected, _: 31, 0;
    }
}

register_block! {
    /// The registers of a PLL, relative to its `CS` register.
    pub struct PllRegs<M> {
        pub cs: PllCs,
        pub pwr: PllPwr,
        pub fbdiv_int: PllFbdivInt,
        pub fbdiv_frac: PllFbdivFrac,
        pub prim: PllPrim,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// Control and status (`PLL_*_CS`).
    pub struct PllCs(u32) {
        /// Set once the PLL is locked (`PLL_CS_LOCK`).
        pub bool, lock, _: 31;
        /// The divider of the reference clock.
        pub u8, refdiv, set_refdiv: 5, 0;
    }

    #[register(offset = 0x4, mode = RW)]
    /// Power-down controls (`PLL_*_PWR`). A set bit powers its block down.
    pub struct PllPwr(u32) {
        /// The whole PLL (`PLL_PWR_PD`).
        pub bool, pd, set_pd: 0;
        /// The DAC (`PLL_PWR_DACPD`).
        pub bool, dacpd, set_dacpd: 1;
        /// The delta-sigma modulator, needed for a fractional feedback divider (`PLL_PWR_DSMPD`).
        pub bool, dsmpd, set_dsmpd: 2;
        /// The post-dividers (`PLL_PWR_POSTDIVPD`).
        pub bool, postdivpd, set_postdivpd: 3;
        /// The phase outputs (`PLL_PWR_4PHASEPD`).
        pub bool, four_phase_pd, set_four_phase_pd: 4;
        /// The VCO (`PLL_PWR_VCOPD`).
        pub bool, vcopd, set_vcopd: 5;
    }

    #[register(offset = 0x8, mode = RW)]
    /// Integer part of the feedback divider (`PLL_*_FBDIV_INT`).
    pub struct PllFbdivInt(u32) {
        pub u32, fbdiv_int, set_fbdiv_int: 31, 0;
    }

    #[register(offset = 0xc, mode = RW)]
    /// Fractional part of the feedback divider, in 1/2^24 (`PLL_*_FBDIV_FRAC`).
    pub struct PllFbdivFrac(u32) {
        pub u32, fbdiv_frac, set_fbdiv_frac: 23, 0;
    }

    #[register(offset = 0x10, mode = RW)]
    /// The primary output: post-dividers and phase output (`PLL_*_PRIM`).
    pub struct PllPrim(u32) {
        /// The first post-divider, 1 to 7 (`PLL_PRIM_DIV1`).
        pub u8, div1, set_div1: 18, 16;
        /// The second post-divider, 1 to 7 (`PLL_PRIM_DIV2`).
        pub u8, div2, set_div2: 14, 12;
        /// Whether the phase output runs (`PLL_PH_EN`).
        pub bool, phase_enable, set_phase_enable: 4;
        /// The phase of the phase output, in multiples of 90 degrees.
        pub u8, phase, set_phase: 1, 0;
    }
}

register_block! {
    /// The secondary or tertiary divider of a PLL, relative to its register.
    pub struct PllDivRegs<M> {
        pub ctrl: PllDivCtrl,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// A secondary or tertiary divider (`PLL_*_SEC`, `PLL_AUDIO_TERN`).
    pub struct PllDivCtrl(u32) {
        /// Set if the divider exists (`PLL_SEC_IMPL`).
        pub bool, implemented, _: 31;
        /// Holds the divider in reset, which stops its output (`PLL_SEC_RST`).
        pub bool, rst, set_rst: 16;
        /// The divider, 8 to 19. Other values divide by 19 (`PLL_SEC_DIV`).
        pub u8, div, set_div: 12, 8;
    }
}

register_block! {
    /// The registers of a frequency counter, relative to its `REF_KHZ` register.
    pub struct FcRegs<M> {
        pub ref_khz: FcRefKhz,
        pub min_khz: FcMinKhz,
        pub max_khz: FcMaxKhz,
        pub delay: FcDelay,
        pub interval: FcInterval,
        pub src: FcSrc,
        pub status: FcStatus,
        pub result: FcResult,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// Frequency of the counter's reference clock in kHz (`FC0_REF_KHZ`).
    pub struct FcRefKhz(u32) {
        pub u32, khz, set_khz: 24, 0;
    }

    #[register(offset = 0x4, mode = RW)]
    /// Lowest expected frequency in kHz (`FC0_MIN_KHZ`).
    pub struct FcMinKhz(u32) {
        pub u32, khz, set_khz: 24, 0;
    }

    #[register(offset = 0x8, mode = RW)]
    /// Highest expected frequency in kHz (`FC0_MAX_KHZ`).
    pub struct FcMaxKhz(u32) {
        pub u32, khz, set_khz: 24, 0;
    }

    #[register(offset = 0xc, mode = RW)]
    /// Delay before counting (`FC0_DELAY`).
    pub struct FcDelay(u32) {
        pub u32, delay, set_delay: 31, 0;
    }

    #[register(offset = 0x10, mode = RW)]
    /// Length of the count (`FC0_INTERVAL`).
    pub struct FcInterval(u32) {
        pub u32, interval, set_interval: 31, 0;
    }

    #[register(offset = 0x14, mode = RW)]
    /// The clock to measure (`FC0_SRC`). Writing a non-zero source starts a count, 0 stops the
    /// counter.
    pub struct FcSrc(u32) {
        pub u32, src, set_src: 31, 0;
    }

    #[register(offset = 0x18, mode = RO)]
    /// Frequency counter status (`FC0_STATUS`).
    pub struct FcStatus(u32) {
        /// Set while counting (`FC0_STATUS_RUNNING`).
        pub bool, running, _: 8;
        /// Set once the count is done (`FC0_STATUS_DONE`).
        pub bool, done, _: 4;
    }

    #[register(offset = 0x1c, mode = RO)]
    /// The measured frequency (`FC0_RESULT`).
    pub struct FcResult(u32) {
        /// The integer part, in kHz.
        pub u32, khz, _: 31, 5;
        /// The fractional part, in 1/32 kHz (`FC0_RESULT_FRAC_SHIFT`).
        pub u8, frac, _: 4, 0;
    }
}

/// The offset of the PLL with the given index (0 = sys, 1 = audio, 2 = video).
pub const fn pll_offset(index: usize) -> usize {
    PLLS_OFFSET + index * PLL_STRIDE
}

/// The offset of the frequency counter with the given index.
pub const fn fc_offset(index: usize) -> usize {
    FCS_OFFSET + index * FC_STRIDE
}

#[cfg(test)]
mod tests {
    use super::*;

    // Offsets from Linux's `drivers/clk/clk-rp1.c`.
    #[test]
    fn offsets_match_linux() {
        assert_eq!(pll_offset(0), 0x8000); // PLL_SYS_CS
        assert_eq!(pll_offset(1), 0xc000); // PLL_AUDIO_CS
        assert_eq!(pll_offset(2), 0x10000); // PLL_VIDEO_CS
        assert_eq!(pll_offset(0) + PLL_SEC_OFFSET, 0x8014); // PLL_SYS_SEC
        assert_eq!(pll_offset(1) + PLL_TERN_OFFSET, 0xc018); // PLL_AUDIO_TERN
        assert_eq!(fc_offset(0) + 0x1c, 0x238); // FC0_RESULT
        // The video PLL's SEC register is the last one the controller maps.
        assert!(pll_offset(2) + PLL_SEC_OFFSET + 4 <= CONTROLLER_SIZE);
    }
}

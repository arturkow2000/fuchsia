// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The clocks of the RP1 clock controller and how they connect, from `clk_desc_array` in Linux's
//! `drivers/clk/clk-rp1.c`.
//!
//! The tree:
//!
//! * `xosc`, the 50 MHz crystal oscillator outside the controller, feeds the three PLL cores.
//! * Each PLL core (`pll_*_core`) feeds its primary output (`pll_*`, through two post-dividers)
//!   and its secondary divider (`pll_*_sec`). The audio PLL also has a tertiary divider
//!   (`pll_audio_tern`).
//! * Each primary output feeds a phase output at half its rate (`pll_*_pri_ph`).
//! * The clock generators (`clk_*`) each select one of their inputs through a mux and divide it.
//!   Their inputs are `xosc`, PLL outputs, GPIO clock inputs and, for `clk_gp*`, other
//!   generators.

use crate::registers::{PLL_SEC_OFFSET, PLL_TERN_OFFSET, VIDEO_CLOCKS_OFFSET};

/// The rate of `xosc`, the crystal oscillator that feeds the controller (`clk_xosc` in the
/// devicetree).
pub const XOSC_HZ: u64 = 50_000_000;

macro_rules! clock_ids {
    ($($(#[$attr:meta])* $name:ident = $id:literal, $dt_name:literal;)*) => {
        /// A clock of the controller. The values are the clock IDs of the devicetree (`RP1_*` in
        /// `dt-bindings/clock/rp1.h`), which `ClockIdsMetadata` and `InitMetadata` use.
        ///
        /// IDs 7 (`RP1_PLL_SYS_SEC_PH`) and 24 to 28 (`RP1_CLK_PCIE_AUX`, `RP1_CLK_USBH*`)
        /// aren't implemented by Linux either.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u32)]
        pub enum ClockId {
            $($(#[$attr])* $name = $id,)*
        }

        impl ClockId {
            /// Every clock, in ID order.
            pub const ALL: &[ClockId] = &[$(ClockId::$name,)*];

            /// Returns the clock with the given devicetree ID.
            pub fn from_raw(id: u32) -> Option<Self> {
                match id {
                    $($id => Some(ClockId::$name),)*
                    _ => None,
                }
            }

            /// The name of the clock, as Linux names it.
            pub fn name(self) -> &'static str {
                match self {
                    $(ClockId::$name => $dt_name,)*
                }
            }
        }
    };
}

clock_ids! {
    PllSysCore = 0, "pll_sys_core";
    PllAudioCore = 1, "pll_audio_core";
    PllVideoCore = 2, "pll_video_core";
    PllSys = 3, "pll_sys";
    PllAudio = 4, "pll_audio";
    PllVideo = 5, "pll_video";
    PllSysPriPh = 6, "pll_sys_pri_ph";
    PllAudioPriPh = 8, "pll_audio_pri_ph";
    PllSysSec = 9, "pll_sys_sec";
    PllAudioSec = 10, "pll_audio_sec";
    PllVideoSec = 11, "pll_video_sec";
    ClkSys = 12, "clk_sys";
    ClkSlowSys = 13, "clk_slow_sys";
    ClkDma = 14, "clk_dma";
    ClkUart = 15, "clk_uart";
    ClkEth = 16, "clk_eth";
    ClkPwm0 = 17, "clk_pwm0";
    ClkPwm1 = 18, "clk_pwm1";
    ClkAudioIn = 19, "clk_audio_in";
    ClkAudioOut = 20, "clk_audio_out";
    ClkI2s = 21, "clk_i2s";
    ClkMipi0Cfg = 22, "clk_mipi0_cfg";
    ClkMipi1Cfg = 23, "clk_mipi1_cfg";
    ClkEthTsu = 29, "clk_eth_tsu";
    ClkAdc = 30, "clk_adc";
    ClkSdioTimer = 31, "clk_sdio_timer";
    ClkSdioAltSrc = 32, "clk_sdio_alt_src";
    ClkGp0 = 33, "clk_gp0";
    ClkGp1 = 34, "clk_gp1";
    ClkGp2 = 35, "clk_gp2";
    ClkGp3 = 36, "clk_gp3";
    ClkGp4 = 37, "clk_gp4";
    ClkGp5 = 38, "clk_gp5";
    ClkVec = 39, "clk_vec";
    ClkDpi = 40, "clk_dpi";
    ClkMipi0Dpi = 41, "clk_mipi0_dpi";
    ClkMipi1Dpi = 42, "clk_mipi1_dpi";
    PllVideoPriPh = 43, "pll_video_pri_ph";
    PllAudioTern = 44, "pll_audio_tern";
    /// The DSI byte clock of MIPI0, which the DSI controller generates. The DSI driver tells this
    /// driver its rate with `SetRate`.
    Mipi0DsiByteclk = 45, "clksrc_mipi0_dsi_byteclk";
    /// The DSI byte clock of MIPI1; see [`ClockId::Mipi0DsiByteclk`].
    Mipi1DsiByteclk = 46, "clksrc_mipi1_dsi_byteclk";
}

/// One of the three PLLs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pll {
    Sys = 0,
    Audio = 1,
    Video = 2,
}

impl Pll {
    pub fn index(self) -> usize {
        self as usize
    }

    /// The core of this PLL.
    pub fn core(self) -> ClockId {
        match self {
            Pll::Sys => ClockId::PllSysCore,
            Pll::Audio => ClockId::PllAudioCore,
            Pll::Video => ClockId::PllVideoCore,
        }
    }

    /// The primary output of this PLL.
    pub fn prim(self) -> ClockId {
        match self {
            Pll::Sys => ClockId::PllSys,
            Pll::Audio => ClockId::PllAudio,
            Pll::Video => ClockId::PllVideo,
        }
    }
}

/// An input of a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// The crystal oscillator.
    Xosc,
    /// A clock of this controller.
    Clock(ClockId),
    /// The GPIO clock input `clksrc_gp<n>`. The devicetree disables these, so, as in Linux, they
    /// can't be selected and have no known rate.
    Gpio(u8),
    /// An input that doesn't exist, or that Linux disables (an empty or `-` parent name).
    None,
}

/// What a clock is, and the hardware that controls it.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// The core of a PLL, fed by `xosc` (`rp1_pll_core_ops`).
    PllCore(Pll),
    /// The primary output of a PLL, its core divided by two post-dividers (`rp1_pll_ops`). It
    /// can't be gated.
    PllPrim(Pll),
    /// The phase output of a PLL, its primary output divided by 2 (`rp1_pll_ph_ops`).
    PllPh(Pll),
    /// A secondary or tertiary divider of a PLL, fed by its core (`rp1_pll_divider_ops`).
    PllDiv {
        pll: Pll,
        /// The offset of the divider's register in the PLL: `PLL_SEC_OFFSET` or
        /// `PLL_TERN_OFFSET`.
        offset: usize,
    },
    /// A clock generator (`rp1_clk_ops`).
    Gen(&'static GenDesc),
    /// A clock generated outside this controller whose rate another driver sets with `SetRate`
    /// (`rp1_varsrc_ops`).
    VarSrc,
}

/// A clock generator (`struct rp1_clock_data`).
#[derive(Debug)]
pub struct GenDesc {
    /// The offset of its `CTRL` register.
    pub offset: usize,
    /// The inputs of its muxes. The first `num_std` are inputs of the glitchless mux, selected
    /// by `CTRL.SRC`; the rest are inputs of the auxiliary mux, selected by `CTRL.AUXSRC` with
    /// `CTRL.SRC` set to `SRC_AUX`.
    pub inputs: &'static [Input],
    /// The number of inputs of the glitchless mux.
    pub num_std: usize,
    /// The bits of `CTRL.SRC` that exist.
    pub src_mask: u8,
    /// Whether it has a fractional divider (`DIV_FRAC`).
    pub has_frac: bool,
    /// The largest integer part of its divider.
    pub div_int_max: u32,
    /// The highest rate it may run at.
    pub max_hz: u64,
    /// Its bit in `GPCLK_OE_CTRL`, for a general purpose clock.
    pub gpclk: Option<usize>,
    /// Whether it must always run (`CLK_IS_CRITICAL`).
    pub critical: bool,
    /// Whether `SetRate` keeps its current input if that one can give the rate
    /// (`CLK_SET_RATE_NO_REPARENT`). The display drivers choose the inputs of the video clocks.
    pub no_reparent: bool,
}

const MHZ: u64 = 1_000_000;
const KHZ: u64 = 1_000;
const DIV_INT_8BIT_MAX: u32 = 0xff;
const DIV_INT_16BIT_MAX: u32 = 0xffff;
const DIV_INT_24BIT_MAX: u32 = 0xff_ffff;

/// A generator with Linux's defaults; override what differs.
const GEN: GenDesc = GenDesc {
    offset: 0,
    inputs: &[],
    num_std: 0,
    src_mask: 0,
    has_frac: false,
    div_int_max: DIV_INT_8BIT_MAX,
    max_hz: 0,
    gpclk: None,
    critical: false,
    no_reparent: false,
};

use ClockId as C;
use Input::{Clock as K, Gpio as G, None as N, Xosc as X};

static CLK_SYS: GenDesc = GenDesc {
    offset: 0x14,
    // Index 1 selects the auxiliary mux, which has no inputs.
    inputs: &[X, N, K(C::PllSys)],
    num_std: 3,
    src_mask: 0x3,
    div_int_max: DIV_INT_24BIT_MAX,
    max_hz: 200 * MHZ,
    critical: true,
    ..GEN
};
static CLK_SLOW_SYS: GenDesc = GenDesc {
    offset: 0x24,
    inputs: &[X],
    num_std: 1,
    src_mask: 0x1,
    max_hz: 50 * MHZ,
    critical: true,
    ..GEN
};
static CLK_DMA: GenDesc = GenDesc {
    offset: 0x44,
    inputs: &[K(C::PllSysPriPh), K(C::PllVideo), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 100 * MHZ,
    ..GEN
};
static CLK_UART: GenDesc = GenDesc {
    offset: 0x54,
    inputs: &[K(C::PllSysPriPh), K(C::PllVideo), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 100 * MHZ,
    ..GEN
};
static CLK_ETH: GenDesc = GenDesc {
    offset: 0x64,
    inputs: &[K(C::PllSysSec), K(C::PllSys), K(C::PllVideoSec), G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 125 * MHZ,
    ..GEN
};
// Linux disables `pll_audio_pri_ph` as an input of the PWM, audio and ADC clocks.
static CLK_PWM0: GenDesc = GenDesc {
    offset: 0x74,
    inputs: &[N, K(C::PllVideoSec), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    has_frac: true,
    div_int_max: DIV_INT_16BIT_MAX,
    max_hz: 76_800 * KHZ,
    ..GEN
};
static CLK_PWM1: GenDesc = GenDesc {
    offset: 0x84,
    inputs: &[N, K(C::PllVideoSec), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    has_frac: true,
    div_int_max: DIV_INT_16BIT_MAX,
    max_hz: 76_800 * KHZ,
    ..GEN
};
// Linux disables `pll_audio`, `pll_audio_pri_ph` and `pll_audio_sec`.
static CLK_AUDIO_IN: GenDesc = GenDesc {
    offset: 0x94,
    inputs: &[N, N, N, K(C::PllVideoSec), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 76_800 * KHZ,
    ..GEN
};
// Linux disables `pll_audio`.
static CLK_AUDIO_OUT: GenDesc = GenDesc {
    offset: 0xa4,
    inputs: &[N, K(C::PllAudioSec), K(C::PllVideoSec), X, G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 153_600 * KHZ,
    ..GEN
};
static CLK_I2S: GenDesc = GenDesc {
    offset: 0xb4,
    inputs: &[X, K(C::PllAudio), K(C::PllAudioSec), G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 50 * MHZ,
    ..GEN
};
static CLK_MIPI0_CFG: GenDesc = GenDesc { offset: 0xc4, inputs: &[X], max_hz: 50 * MHZ, ..GEN };
static CLK_MIPI1_CFG: GenDesc =
    GenDesc { offset: 0xd4, inputs: &[X], src_mask: 0x1, max_hz: 50 * MHZ, ..GEN };
static CLK_ETH_TSU: GenDesc = GenDesc {
    offset: 0x134,
    inputs: &[X, K(C::PllVideoSec), G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 50 * MHZ,
    ..GEN
};
// Linux disables `pll_audio_tern`.
static CLK_ADC: GenDesc = GenDesc {
    offset: 0x144,
    inputs: &[X, N, G(0), G(1), G(2), G(3), G(4), G(5)],
    max_hz: 50 * MHZ,
    ..GEN
};
static CLK_SDIO_TIMER: GenDesc = GenDesc { offset: 0x154, inputs: &[X], max_hz: 50 * MHZ, ..GEN };
static CLK_SDIO_ALT_SRC: GenDesc =
    GenDesc { offset: 0x164, inputs: &[K(C::PllSys)], max_hz: 200 * MHZ, ..GEN };

/// A general purpose clock. Linux disables its audio PLL inputs.
const fn gp(index: usize, offset: usize, inputs: &'static [Input]) -> GenDesc {
    GenDesc {
        offset,
        inputs,
        has_frac: true,
        div_int_max: DIV_INT_16BIT_MAX,
        max_hz: 100 * MHZ,
        gpclk: Some(index),
        ..GEN
    }
}
static CLK_GP0: GenDesc = gp(
    0,
    0x174,
    &[
        X,
        G(1),
        G(2),
        G(3),
        G(4),
        G(5),
        K(C::PllSys),
        N,
        N,
        N,
        K(C::ClkI2s),
        K(C::ClkAdc),
        N,
        N,
        N,
        K(C::ClkSys),
    ],
);
static CLK_GP1: GenDesc = gp(
    1,
    0x184,
    &[
        K(C::ClkSdioTimer),
        G(0),
        G(2),
        G(3),
        G(4),
        G(5),
        K(C::PllSysPriPh),
        N,
        N,
        N,
        K(C::ClkAdc),
        K(C::ClkDpi),
        K(C::ClkPwm0),
        N,
        N,
        N,
    ],
);
static CLK_GP2: GenDesc = gp(
    2,
    0x194,
    &[
        K(C::ClkSdioAltSrc),
        G(0),
        G(1),
        G(3),
        G(4),
        G(5),
        K(C::PllSysSec),
        N,
        K(C::PllVideo),
        K(C::ClkAudioIn),
        K(C::ClkDpi),
        K(C::ClkPwm0),
        K(C::ClkPwm1),
        K(C::ClkMipi0Dpi),
        K(C::ClkMipi1Cfg),
        K(C::ClkSys),
    ],
);
static CLK_GP3: GenDesc = gp(
    3,
    0x1a4,
    &[
        X,
        G(0),
        G(1),
        G(2),
        G(4),
        G(5),
        N,
        N,
        K(C::PllVideoPriPh),
        K(C::ClkAudioOut),
        N,
        N,
        K(C::ClkMipi1Dpi),
        N,
        N,
        N,
    ],
);
static CLK_GP4: GenDesc = gp(
    4,
    0x1b4,
    &[
        X,
        G(0),
        G(1),
        G(2),
        G(3),
        G(5),
        N,
        K(C::PllVideoSec),
        N,
        N,
        N,
        K(C::ClkMipi0Cfg),
        K(C::ClkUart),
        N,
        N,
        K(C::ClkSys),
    ],
);
static CLK_GP5: GenDesc = gp(
    5,
    0x1c4,
    &[
        X,
        G(0),
        G(1),
        G(2),
        G(3),
        G(4),
        N,
        K(C::PllVideoSec),
        K(C::ClkEthTsu),
        N,
        K(C::ClkVec),
        N,
        N,
        N,
        N,
        N,
    ],
);

// Linux lists 8 inputs for each video clock and notes that there are more.
static CLK_VEC: GenDesc = GenDesc {
    offset: VIDEO_CLOCKS_OFFSET,
    inputs: &[K(C::PllSysPriPh), K(C::PllVideoSec), K(C::PllVideo), G(0), G(1), G(2), G(3), G(4)],
    max_hz: 108 * MHZ,
    no_reparent: true,
    ..GEN
};
static CLK_DPI: GenDesc = GenDesc {
    offset: VIDEO_CLOCKS_OFFSET + 0x10,
    inputs: &[K(C::PllSys), K(C::PllVideoSec), K(C::PllVideo), G(0), G(1), G(2), G(3), G(4)],
    max_hz: 200 * MHZ,
    no_reparent: true,
    ..GEN
};
static CLK_MIPI0_DPI: GenDesc = GenDesc {
    offset: VIDEO_CLOCKS_OFFSET + 0x20,
    inputs: &[
        K(C::PllSys),
        K(C::PllVideoSec),
        K(C::PllVideo),
        K(C::Mipi0DsiByteclk),
        G(0),
        G(1),
        G(2),
        G(3),
    ],
    has_frac: true,
    max_hz: 200 * MHZ,
    no_reparent: true,
    ..GEN
};
static CLK_MIPI1_DPI: GenDesc = GenDesc {
    offset: VIDEO_CLOCKS_OFFSET + 0x30,
    inputs: &[
        K(C::PllSys),
        K(C::PllVideoSec),
        K(C::PllVideo),
        K(C::Mipi1DsiByteclk),
        G(0),
        G(1),
        G(2),
        G(3),
    ],
    has_frac: true,
    max_hz: 200 * MHZ,
    no_reparent: true,
    ..GEN
};

impl ClockId {
    /// What this clock is.
    pub fn kind(self) -> Kind {
        use Kind::*;
        match self {
            C::PllSysCore => PllCore(Pll::Sys),
            C::PllAudioCore => PllCore(Pll::Audio),
            C::PllVideoCore => PllCore(Pll::Video),
            C::PllSys => PllPrim(Pll::Sys),
            C::PllAudio => PllPrim(Pll::Audio),
            C::PllVideo => PllPrim(Pll::Video),
            C::PllSysPriPh => PllPh(Pll::Sys),
            C::PllAudioPriPh => PllPh(Pll::Audio),
            C::PllVideoPriPh => PllPh(Pll::Video),
            C::PllSysSec => PllDiv { pll: Pll::Sys, offset: PLL_SEC_OFFSET },
            C::PllAudioSec => PllDiv { pll: Pll::Audio, offset: PLL_SEC_OFFSET },
            C::PllVideoSec => PllDiv { pll: Pll::Video, offset: PLL_SEC_OFFSET },
            C::PllAudioTern => PllDiv { pll: Pll::Audio, offset: PLL_TERN_OFFSET },
            C::ClkSys => Gen(&CLK_SYS),
            C::ClkSlowSys => Gen(&CLK_SLOW_SYS),
            C::ClkDma => Gen(&CLK_DMA),
            C::ClkUart => Gen(&CLK_UART),
            C::ClkEth => Gen(&CLK_ETH),
            C::ClkPwm0 => Gen(&CLK_PWM0),
            C::ClkPwm1 => Gen(&CLK_PWM1),
            C::ClkAudioIn => Gen(&CLK_AUDIO_IN),
            C::ClkAudioOut => Gen(&CLK_AUDIO_OUT),
            C::ClkI2s => Gen(&CLK_I2S),
            C::ClkMipi0Cfg => Gen(&CLK_MIPI0_CFG),
            C::ClkMipi1Cfg => Gen(&CLK_MIPI1_CFG),
            C::ClkEthTsu => Gen(&CLK_ETH_TSU),
            C::ClkAdc => Gen(&CLK_ADC),
            C::ClkSdioTimer => Gen(&CLK_SDIO_TIMER),
            C::ClkSdioAltSrc => Gen(&CLK_SDIO_ALT_SRC),
            C::ClkGp0 => Gen(&CLK_GP0),
            C::ClkGp1 => Gen(&CLK_GP1),
            C::ClkGp2 => Gen(&CLK_GP2),
            C::ClkGp3 => Gen(&CLK_GP3),
            C::ClkGp4 => Gen(&CLK_GP4),
            C::ClkGp5 => Gen(&CLK_GP5),
            C::ClkVec => Gen(&CLK_VEC),
            C::ClkDpi => Gen(&CLK_DPI),
            C::ClkMipi0Dpi => Gen(&CLK_MIPI0_DPI),
            C::ClkMipi1Dpi => Gen(&CLK_MIPI1_DPI),
            C::Mipi0DsiByteclk | C::Mipi1DsiByteclk => VarSrc,
        }
    }

    /// Whether this clock must always run (`CLK_IS_CRITICAL`): the PLL cores, `clk_sys` and
    /// `clk_slow_sys`.
    pub fn is_critical(self) -> bool {
        match self.kind() {
            Kind::PllCore(_) => true,
            Kind::Gen(desc) => desc.critical,
            _ => false,
        }
    }

    /// The input of a clock with a single, fixed input. `None` for a generator, whose input
    /// depends on its mux.
    pub fn fixed_input(self) -> Option<Input> {
        match self.kind() {
            Kind::PllCore(_) => Some(Input::Xosc),
            Kind::PllPrim(pll) => Some(Input::Clock(pll.core())),
            Kind::PllPh(pll) => Some(Input::Clock(pll.prim())),
            Kind::PllDiv { pll, .. } => Some(Input::Clock(pll.core())),
            Kind::Gen(_) => None,
            Kind::VarSrc => Some(Input::None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for &id in ClockId::ALL {
            assert_eq!(ClockId::from_raw(id as u32), Some(id));
        }
        for missing in [7, 24, 25, 26, 27, 28, 47] {
            assert_eq!(ClockId::from_raw(missing), None);
        }
    }

    #[test]
    fn generators_are_consistent() {
        for &id in ClockId::ALL {
            let Kind::Gen(desc) = id.kind() else { continue };
            assert!(desc.max_hz > 0, "{id:?}");
            // CTRL.AUXSRC has 5 bits.
            assert!(desc.inputs.len() - desc.num_std <= 32, "{id:?}");
            // Index `SRC_AUX` of the glitchless mux selects the auxiliary mux.
            if desc.num_std > 1 {
                assert_eq!(desc.inputs[1], Input::None, "{id:?}");
            }
            // A clock never feeds itself.
            assert!(!desc.inputs.contains(&Input::Clock(id)), "{id:?}");
        }
    }

    // Offsets from Linux's `drivers/clk/clk-rp1.c`.
    #[test]
    fn generator_offsets_match_linux() {
        let offset = |id: ClockId| match id.kind() {
            Kind::Gen(desc) => desc.offset,
            _ => unreachable!(),
        };
        assert_eq!(offset(C::ClkSys), 0x14);
        assert_eq!(offset(C::ClkEthTsu), 0x134);
        assert_eq!(offset(C::ClkGp5), 0x1c4);
        assert_eq!(offset(C::ClkMipi1Dpi), 0x4030);
    }
}

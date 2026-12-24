// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Divider calculations, ported from Linux's `drivers/clk/clk-rp1.c`.
//!
//! Each calculation takes a [`Round`] mode. `SetRate` uses [`Round::Nearest`], which picks what
//! Linux picks. `QuerySupportedRate` must not report a rate above the requested one, so it uses
//! [`Round::Down`].

use crate::registers::GEN_DIV_FRAC_BITS;

/// How to round a rate that can't be reached exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// The closest rate, as Linux's `round_rate` and `determine_rate`.
    Nearest,
    /// The highest rate that doesn't exceed the requested one.
    Down,
}

impl Round {
    /// Whether `rate` is acceptable for a request of `target`.
    fn allows(self, rate: u64, target: u64) -> bool {
        self == Round::Nearest || rate <= target
    }
}

fn div_nearest(a: u128, b: u128) -> u128 {
    (a + b / 2) / b
}

/// The lowest rate of a PLL core: Linux requires the reference to be at most VCO / 16.
pub const fn core_min_hz(parent_hz: u64) -> u64 {
    parent_hz * 16
}

/// The highest rate of a PLL core, from Linux's `calc_core_pll_rate`.
pub const CORE_MAX_HZ: u64 = 2_400_000_000;

/// The feedback divider of a PLL core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoreConfig {
    pub fbdiv_int: u32,
    pub fbdiv_frac: u32,
}

impl CoreConfig {
    /// The rate of the core, ignoring the reference divider as Linux does
    /// (`rp1_pll_core_recalc_rate`).
    pub fn rate(self, parent_hz: u64) -> u64 {
        let fbdiv = (u128::from(self.fbdiv_int) << 24) + u128::from(self.fbdiv_frac);
        ((u128::from(parent_hz) * fbdiv + (1 << 23)) >> 24) as u64
    }

    pub fn is_fractional(self) -> bool {
        self.fbdiv_frac != 0
    }
}

/// The feedback divider for `hz` (`get_pll_core_divider`), and the rate it gives.
pub fn core_config(hz: u64, parent_hz: u64, round: Round) -> Option<(CoreConfig, u64)> {
    if parent_hz == 0 || hz < core_min_hz(parent_hz) || hz > CORE_MAX_HZ {
        return None;
    }
    let split = |fbdiv: u128| CoreConfig {
        fbdiv_int: (fbdiv >> 24) as u32,
        fbdiv_frac: (fbdiv & 0xff_ffff) as u32,
    };
    // The ratio of the VCO to the reference, in 32.32 fixed point, rounded at 24 fractional bits.
    let (hz128, parent) = (u128::from(hz), u128::from(parent_hz));
    let mut fbdiv = match round {
        Round::Nearest => (div_nearest(hz128 << 32, parent) + (1 << 7)) >> 8,
        Round::Down => (hz128 << 24) / parent,
    };
    // `CoreConfig::rate` rounds to the nearest Hz, which can be just above `hz`.
    if !round.allows(split(fbdiv).rate(parent_hz), hz) {
        fbdiv -= 1;
    }
    let config = split(fbdiv);
    Some((config, config.rate(parent_hz)))
}

/// The rate of a primary output (`rp1_pll_recalc_rate`).
pub fn prim_rate(parent_hz: u64, div1: u8, div2: u8) -> Option<u64> {
    let div = u64::from(div1) * u64::from(div2);
    (div != 0).then(|| (parent_hz + div / 2) / div)
}

/// The post-dividers of a primary output for `hz` (`get_pll_prim_dividers`), and the rate they
/// give.
pub fn prim_dividers(hz: u64, parent_hz: u64, round: Round) -> Option<(u8, u8, u64)> {
    // Linux falls back to the largest divider, 7 * 7.
    let mut best: Option<(u8, u8, u64)> = match round {
        Round::Nearest => Some((7, 7, prim_rate(parent_hz, 7, 7)?)),
        Round::Down => None,
    };
    for div1 in 1..=7 {
        for div2 in 1..=div1 {
            let rate = prim_rate(parent_hz, div1, div2)?;
            if !round.allows(rate, hz) {
                continue;
            }
            if rate == hz {
                return Some((div1, div2, rate));
            }
            if best.is_none_or(|(_, _, best)| rate.abs_diff(hz) < best.abs_diff(hz)) {
                best = Some((div1, div2, rate));
            }
        }
    }
    best
}

/// The divider that a value of `PLL_SEC_DIV` gives (`pll_sec_div_table`).
pub fn pll_div_value(field: u8) -> u64 {
    match field {
        8..=19 => u64::from(field),
        _ => 19,
    }
}

/// The rate of a secondary or tertiary divider (`clk_divider_ops.recalc_rate`).
pub fn pll_div_rate(parent_hz: u64, field: u8) -> u64 {
    parent_hz.div_ceil(pll_div_value(field))
}

/// The divider of a secondary or tertiary output for `hz`, and the rate it gives.
///
/// Linux rounds to the closest rate in `round_rate` and sets the divider that gives it.
pub fn pll_div(hz: u64, parent_hz: u64, round: Round) -> Option<(u8, u64)> {
    (8..=19u8)
        .map(|div| (div, pll_div_rate(parent_hz, div)))
        .filter(|&(_, rate)| round.allows(rate, hz))
        .min_by_key(|&(_, rate)| rate.abs_diff(hz))
}

/// The divider of a clock generator, in 16.16 fixed point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenDiv(pub u64);

impl GenDiv {
    /// The divider in `DIV_INT` and `DIV_FRAC`. An integer part of 0 divides by 2^16.
    pub fn from_registers(div_int: u32, div_frac: u16) -> Self {
        let div_int = if div_int == 0 { 1 << 16 } else { u64::from(div_int) };
        GenDiv((div_int << GEN_DIV_FRAC_BITS) | u64::from(div_frac))
    }

    pub fn int(self) -> u32 {
        (self.0 >> GEN_DIV_FRAC_BITS) as u32
    }

    pub fn frac(self) -> u16 {
        (self.0 & 0xffff) as u16
    }

    /// The rate it gives (`rp1_clock_recalc_rate`).
    pub fn rate(self, parent_hz: u64) -> u64 {
        ((u128::from(parent_hz) << GEN_DIV_FRAC_BITS) / u128::from(self.0)) as u64
    }
}

/// The limits of a clock generator's divider.
#[derive(Clone, Copy, Debug)]
pub struct GenLimits {
    pub has_frac: bool,
    pub div_int_max: u32,
    pub max_hz: u64,
}

/// The divider of a clock generator for `hz` from an input at `parent_hz`, and the rate it gives
/// (`rp1_clock_choose_div` and the overclocking check of `rp1_clock_choose_div_and_prate`).
pub fn gen_div(hz: u64, parent_hz: u64, limits: GenLimits, round: Round) -> Option<(GenDiv, u64)> {
    let frac_bits = GEN_DIV_FRAC_BITS;
    // Tolerate a parent a little below `hz`, as Linux does, because of earlier rounding.
    if hz == 0 || hz > parent_hz + (parent_hz >> frac_bits) {
        return None;
    }
    let (hz128, parent) = (u128::from(hz), u128::from(parent_hz));
    let div = match (limits.has_frac, round) {
        (true, Round::Nearest) => div_nearest(parent << frac_bits, hz128),
        (true, Round::Down) => (parent << frac_bits).div_ceil(hz128),
        (false, Round::Nearest) => div_nearest(parent, hz128) << frac_bits,
        (false, Round::Down) => parent.div_ceil(hz128) << frac_bits,
    };
    let div = div.clamp(1 << frac_bits, u128::from(limits.div_int_max) << frac_bits);
    let div = GenDiv(div as u64);
    let rate = div.rate(parent_hz);
    // Linux tolerates a tiny error (1 Hz in 33 MHz) from the PLL cores' rounding.
    if rate > limits.max_hz + (limits.max_hz >> 25) || !round.allows(rate, hz) {
        return None;
    }
    Some((div, rate))
}

/// A configuration of the audio path for `clk_i2s` (`calc_core_pll_rate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioPath {
    pub core: CoreConfig,
    pub core_hz: u64,
    pub audio_hz: u64,
    pub i2s_hz: u64,
}

/// Chooses rates for `pll_audio_core`, `pll_audio` and `clk_i2s` that give `hz` from `clk_i2s`
/// (`calc_core_pll_rate`). The core runs at the lowest rate that is at least `core_min_hz` and is
/// a multiple of `hz` by a post-divider and an `clk_i2s` divider.
pub fn audio_path(hz: u64, xosc_hz: u64, round: Round) -> Option<AudioPath> {
    const PRIM_DIVS: [u64; 24] =
        [2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 15, 16, 18, 20, 21, 24, 25, 28, 30, 35, 36, 42, 49];
    let core_min = core_min_hz(xosc_hz);
    let mut best: Option<(u64, u64, u64)> = None;
    for div_prim in PRIM_DIVS {
        let core_hz = |div_clk: u64| hz.saturating_mul(div_clk).saturating_mul(div_prim);
        let Some(div_clk) = (1..=256u64).find(|&div_clk| core_hz(div_clk) >= core_min) else {
            continue;
        };
        let core_hz = core_hz(div_clk);
        if best.is_none_or(|(best, _, _)| core_hz < best) {
            best = Some((core_hz, div_prim, div_clk));
        }
    }
    let (target_core_hz, div_prim, div_clk) = best?;
    if target_core_hz >= CORE_MAX_HZ {
        return None;
    }
    let (core, core_hz) = core_config(target_core_hz, xosc_hz, round)?;
    let audio_hz = (core_hz + div_prim / 2) / div_prim;
    let i2s_hz = (audio_hz + div_clk / 2) / div_clk;
    round.allows(i2s_hz, hz).then_some(AudioPath { core, core_hz, audio_hz, i2s_hz })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XOSC: u64 = 50_000_000;

    #[test]
    fn core_integer_rate() {
        let (config, hz) = core_config(1_000_000_000, XOSC, Round::Nearest).unwrap();
        assert_eq!(config, CoreConfig { fbdiv_int: 20, fbdiv_frac: 0 });
        assert_eq!(hz, 1_000_000_000);
        assert!(!config.is_fractional());
    }

    #[test]
    fn core_fractional_rate() {
        // pll_audio_core's assigned rate: 30.72 times the crystal.
        let (config, hz) = core_config(1_536_000_000, XOSC, Round::Nearest).unwrap();
        assert_eq!(config.fbdiv_int, 30);
        // 0.72 * 2^24, rounded.
        assert_eq!(config.fbdiv_frac, 12_079_596);
        assert!(config.is_fractional());
        assert!(hz.abs_diff(1_536_000_000) <= 1);

        let (_, down) = core_config(1_536_000_000, XOSC, Round::Down).unwrap();
        assert!(down <= 1_536_000_000);
        assert!(down.abs_diff(1_536_000_000) <= 3);
    }

    #[test]
    fn core_out_of_range() {
        assert_eq!(core_config(799_999_999, XOSC, Round::Nearest), None);
        assert_eq!(core_config(CORE_MAX_HZ + 1, XOSC, Round::Nearest), None);
        assert_eq!(core_config(1_000_000_000, 0, Round::Nearest), None);
    }

    #[test]
    fn prim_dividers_exact() {
        // pll_sys: 1 GHz / 5.
        let (div1, div2, hz) = prim_dividers(200_000_000, 1_000_000_000, Round::Nearest).unwrap();
        assert_eq!(u32::from(div1) * u32::from(div2), 5);
        assert_eq!(hz, 200_000_000);
        // pll_audio: 1.536 GHz / 25.
        let (div1, div2, hz) = prim_dividers(61_440_000, 1_536_000_000, Round::Nearest).unwrap();
        assert_eq!((div1, div2), (5, 5));
        assert_eq!(hz, 61_440_000);
    }

    #[test]
    fn prim_dividers_round() {
        // Below 1 GHz / 49: Nearest falls back to 7 * 7, Down finds nothing.
        assert_eq!(prim_dividers(1_000_000, 1_000_000_000, Round::Nearest).unwrap().2, 20_408_163);
        assert_eq!(prim_dividers(1_000_000, 1_000_000_000, Round::Down), None);
        // Between 1 GHz / 4 and 1 GHz / 3.
        assert_eq!(
            prim_dividers(300_000_000, 1_000_000_000, Round::Nearest).unwrap().2,
            333_333_333
        );
        assert_eq!(prim_dividers(300_000_000, 1_000_000_000, Round::Down).unwrap().2, 250_000_000);
    }

    #[test]
    fn pll_div_rates() {
        // pll_sys_sec: 1 GHz / 8.
        assert_eq!(pll_div(125_000_000, 1_000_000_000, Round::Nearest), Some((8, 125_000_000)));
        // pll_audio_sec: 1.536 GHz / 10.
        assert_eq!(pll_div(153_600_000, 1_536_000_000, Round::Nearest), Some((10, 153_600_000)));
        // Above 1 GHz / 8.
        assert_eq!(pll_div(200_000_000, 1_000_000_000, Round::Down), Some((8, 125_000_000)));
        assert_eq!(pll_div(200_000_000, 1_000_000_000, Round::Nearest), Some((8, 125_000_000)));
        // Below 1 GHz / 19.
        assert_eq!(pll_div(50_000_000, 1_000_000_000, Round::Down), None);
        assert_eq!(pll_div(50_000_000, 1_000_000_000, Round::Nearest), Some((19, 52_631_579)));
        // Invalid fields divide by 19.
        assert_eq!(pll_div_rate(1_900_000_000, 0), 100_000_000);
    }

    const LIMITS: GenLimits = GenLimits { has_frac: false, div_int_max: 0xff, max_hz: 200_000_000 };
    const FRAC_LIMITS: GenLimits =
        GenLimits { has_frac: true, div_int_max: 0xffff, max_hz: 100_000_000 };

    #[test]
    fn gen_div_integer() {
        let (div, hz) = gen_div(50_000_000, 200_000_000, LIMITS, Round::Nearest).unwrap();
        assert_eq!((div.int(), div.frac()), (4, 0));
        assert_eq!(hz, 50_000_000);
        // 200 MHz / 3 is the nearest to 70 MHz and to 60 MHz, but exceeds 60 MHz.
        assert_eq!(gen_div(70_000_000, 200_000_000, LIMITS, Round::Nearest).unwrap().1, 66_666_666);
        assert_eq!(gen_div(70_000_000, 200_000_000, LIMITS, Round::Down).unwrap().1, 66_666_666);
        assert_eq!(gen_div(60_000_000, 200_000_000, LIMITS, Round::Nearest).unwrap().1, 66_666_666);
        assert_eq!(gen_div(60_000_000, 200_000_000, LIMITS, Round::Down).unwrap().1, 50_000_000);
    }

    #[test]
    fn gen_div_fractional() {
        let (div, hz) = gen_div(3_000_000, 50_000_000, FRAC_LIMITS, Round::Nearest).unwrap();
        assert_eq!(div.int(), 16);
        assert!(div.frac() != 0);
        assert!(hz.abs_diff(3_000_000) <= 1);
        let (_, hz) = gen_div(3_000_000, 50_000_000, FRAC_LIMITS, Round::Down).unwrap();
        assert!(hz <= 3_000_000);
    }

    #[test]
    fn gen_div_limits() {
        // Faster than the parent.
        assert_eq!(gen_div(300_000_000, 200_000_000, LIMITS, Round::Nearest), None);
        // Faster than the clock may run.
        assert_eq!(gen_div(250_000_000, 250_000_000, LIMITS, Round::Nearest), None);
        // Slower than the largest divider: Nearest clamps, Down can't go low enough.
        let (div, hz) = gen_div(1, 200_000_000, LIMITS, Round::Nearest).unwrap();
        assert_eq!(div.int(), 0xff);
        assert_eq!(hz, 784_313);
        assert_eq!(gen_div(1, 200_000_000, LIMITS, Round::Down), None);
    }

    #[test]
    fn gen_div_registers() {
        let div = GenDiv::from_registers(4, 0x8000);
        assert_eq!(div.rate(90_000_000), 20_000_000);
        // An integer part of 0 divides by 2^16.
        assert_eq!(GenDiv::from_registers(0, 0).rate(65_536_000), 1000);
    }

    #[test]
    fn audio_path_48khz() {
        // 48 kHz * 64 = 3.072 MHz, a typical I2S bit clock.
        let path = audio_path(3_072_000, XOSC, Round::Nearest).unwrap();
        assert!(path.core_hz >= core_min_hz(XOSC));
        assert!(path.core_hz < CORE_MAX_HZ);
        assert!(path.i2s_hz.abs_diff(3_072_000) <= 1);
        assert!(path.audio_hz > path.i2s_hz);
    }
}

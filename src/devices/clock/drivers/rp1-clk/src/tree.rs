// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The state of the clock controller and the operations of `fuchsia.hardware.clockimpl`, ported
//! from Linux's `drivers/clk/clk-rp1.c` and the parts of Linux's clock framework it relies on.
//!
//! The driver serializes all calls with one lock around [`ClockTree`], so its methods take
//! `&mut self`.

use fuchsia_async as fasync;
use log::{error, warn};
use mmio::{Mmio, MmioError};
use zx::Status;

use crate::clocks::{ClockId, GenDesc, Input, Kind, Pll, XOSC_HZ};
use crate::rate::{self, AudioPath, CoreConfig, GenDiv, GenLimits, Round};
use crate::registers::{
    CONTROLLER_SIZE, ControllerRegs, GenRegs, PllDivRegs, PllPwr, PllRegs, SRC_AUX, pll_offset,
};

/// How long a PLL may take to lock (`LOCK_TIMEOUT_NS`).
const LOCK_TIMEOUT: zx::MonotonicDuration = zx::MonotonicDuration::from_millis(100);

/// The number of clock IDs, including the unused ones.
const ID_COUNT: usize = 47;

/// A change of rate that [`ClockTree::plan`] chose.
#[derive(Debug)]
enum Plan {
    /// Nothing to write.
    Nothing,
    Core {
        pll: Pll,
        config: CoreConfig,
    },
    Prim {
        pll: Pll,
        div1: u8,
        div2: u8,
    },
    PllDiv {
        pll: Pll,
        offset: usize,
        div: u8,
    },
    Gen {
        desc: &'static GenDesc,
        index: usize,
        div: GenDiv,
        /// For `clk_i2s` from `pll_audio`: the audio PLL's new core and post-dividers.
        audio: Option<(CoreConfig, u8, u8)>,
    },
    VarSrc {
        id: ClockId,
        hz: u64,
    },
}

/// The clock controller.
pub struct ClockTree<M: Mmio> {
    mmio: M,
    /// How many times each clock was enabled and not disabled, by consumers or by its children.
    enable_counts: [u32; ID_COUNT],
    /// The rates of the variable sources, which other drivers set.
    varsrc_hz: [u64; ID_COUNT],
}

impl<M: Mmio> ClockTree<M> {
    /// Creates the tree over the controller's registers.
    pub fn new(mmio: M) -> Result<Self, Status> {
        if mmio.len() < CONTROLLER_SIZE {
            error!("The clock controller's registers are {:#x} bytes, too small", mmio.len());
            return Err(Status::OUT_OF_RANGE);
        }
        Ok(Self { mmio, enable_counts: [0; ID_COUNT], varsrc_hz: [0; ID_COUNT] })
    }

    /// Enables the critical clocks and keeps them enabled, as Linux does with `CLK_IS_CRITICAL`.
    pub async fn enable_critical(&mut self) {
        for &id in ClockId::ALL.iter().filter(|id| id.is_critical()) {
            if let Err(status) = self.enable_chain(id).await {
                error!("Failed to enable critical clock {}: {status}", id.name());
            }
        }
    }

    fn count(&self, id: ClockId) -> u32 {
        self.enable_counts[id as usize]
    }

    fn count_mut(&mut self, id: ClockId) -> &mut u32 {
        &mut self.enable_counts[id as usize]
    }

    // Registers.

    fn controller(&mut self) -> ControllerRegs<OffsetMmio<'_, M>> {
        ControllerRegs::new(OffsetMmio::new(&mut self.mmio, 0))
    }

    fn gen_regs(&mut self, desc: &GenDesc) -> GenRegs<OffsetMmio<'_, M>> {
        GenRegs::new(OffsetMmio::new(&mut self.mmio, desc.offset))
    }

    fn pll_regs(&mut self, pll: Pll) -> PllRegs<OffsetMmio<'_, M>> {
        PllRegs::new(OffsetMmio::new(&mut self.mmio, pll_offset(pll.index())))
    }

    fn pll_div_regs(&mut self, pll: Pll, offset: usize) -> PllDivRegs<OffsetMmio<'_, M>> {
        PllDivRegs::new(OffsetMmio::new(&mut self.mmio, pll_offset(pll.index()) + offset))
    }

    // Topology.

    /// The index of the input that a generator's muxes select (`rp1_clock_get_parent`).
    fn gen_input_index(&mut self, desc: &GenDesc) -> usize {
        let regs = self.gen_regs(desc);
        let ctrl = regs.ctrl().read();
        // `SEL` is one-hot, and 0 while the glitchless mux switches.
        let sel = regs.sel().read().selected();
        let mut index = if sel != 0 {
            sel.trailing_zeros() as usize
        } else {
            (ctrl.src() & desc.src_mask).into()
        };
        if index >= desc.num_std {
            index = SRC_AUX.into();
        }
        if index == usize::from(SRC_AUX) {
            index = desc.num_std + usize::from(ctrl.auxsrc());
        }
        index
    }

    /// Makes a generator's muxes select an input (`rp1_clock_set_parent`).
    fn set_gen_input_index(&mut self, desc: &GenDesc, index: usize) {
        let mask = desc.src_mask;
        self.gen_regs(desc).ctrl_mut().update(|ctrl| {
            let src = if index >= desc.num_std {
                ctrl.set_auxsrc((index - desc.num_std) as u8);
                SRC_AUX
            } else {
                index as u8
            };
            ctrl.set_src((ctrl.src() & !mask) | (src & mask));
        });
    }

    /// The input a clock runs from now.
    fn input(&mut self, id: ClockId) -> Input {
        match id.kind() {
            Kind::Gen(desc) => {
                let index = self.gen_input_index(desc);
                desc.inputs.get(index).copied().unwrap_or(Input::None)
            }
            _ => id.fixed_input().unwrap_or(Input::None),
        }
    }

    fn parent(&mut self, id: ClockId) -> Option<ClockId> {
        match self.input(id) {
            Input::Clock(parent) => Some(parent),
            _ => None,
        }
    }

    // Gating.

    /// Enables a clock and, as needed, its ancestors.
    pub async fn enable(&mut self, id: ClockId) -> Result<(), Status> {
        self.enable_chain(id).await
    }

    async fn enable_chain(&mut self, id: ClockId) -> Result<(), Status> {
        // The clocks that are off, from `id` up, and the first ancestor that is already on.
        let mut off = Vec::new();
        let mut on = None;
        let mut next = Some(id);
        while let Some(clock) = next {
            if self.count(clock) > 0 {
                on = Some(clock);
                break;
            }
            off.push(clock);
            next = self.parent(clock);
        }

        // Turn them on from the top, and back off if one fails.
        for (done, &clock) in off.iter().rev().enumerate() {
            if let Err(status) = self.hw_on(clock).await {
                for &clock in off.iter().rev().take(done + 1).rev() {
                    self.hw_off(clock);
                }
                return Err(status);
            }
        }
        // Each clock that was off is now used once: by the caller or by its child.
        for &clock in &off {
            *self.count_mut(clock) = 1;
        }
        if let Some(clock) = on {
            *self.count_mut(clock) += 1;
        }
        Ok(())
    }

    /// Disables a clock that was enabled and, as needed, its ancestors.
    pub fn disable(&mut self, id: ClockId) -> Result<(), Status> {
        match self.count(id) {
            0 => return Err(Status::BAD_STATE),
            // Only the reference that `enable_critical` took is left.
            1 if id.is_critical() => return Err(Status::BAD_STATE),
            _ => {}
        }
        self.disable_chain(id);
        Ok(())
    }

    fn disable_chain(&mut self, id: ClockId) {
        let mut next = Some(id);
        while let Some(clock) = next {
            let count = self.count_mut(clock);
            *count -= 1;
            if *count > 0 {
                break;
            }
            self.hw_off(clock);
            next = self.parent(clock);
        }
    }

    /// Whether a clock's own gate is open (`is_prepared` in Linux).
    pub fn is_enabled(&mut self, id: ClockId) -> bool {
        match id.kind() {
            // Linux's `rp1_pll_core_is_on` returns the opposite.
            Kind::PllCore(pll) => {
                let regs = self.pll_regs(pll);
                regs.cs().read().lock() && !regs.pwr().read().pd()
            }
            // The primary output has no gate of its own.
            Kind::PllPrim(pll) => self.is_enabled(pll.core()),
            Kind::PllPh(pll) => self.pll_regs(pll).prim().read().phase_enable(),
            Kind::PllDiv { pll, offset } => !self.pll_div_regs(pll, offset).ctrl().read().rst(),
            Kind::Gen(desc) => self.gen_regs(desc).ctrl().read().enable(),
            // Generated and gated elsewhere.
            Kind::VarSrc => true,
        }
    }

    async fn hw_on(&mut self, id: ClockId) -> Result<(), Status> {
        match id.kind() {
            Kind::PllCore(pll) => self.pll_core_on(pll).await,
            Kind::PllPrim(_) | Kind::VarSrc => Ok(()),
            Kind::PllPh(pll) => {
                self.pll_regs(pll).prim_mut().update(|prim| prim.set_phase_enable(true));
                Ok(())
            }
            Kind::PllDiv { pll, offset } => {
                let mut regs = self.pll_div_regs(pll, offset);
                if !regs.ctrl().read().implemented() {
                    warn!("{} isn't implemented", id.name());
                }
                regs.ctrl_mut().update(|ctrl| ctrl.set_rst(false));
                Ok(())
            }
            Kind::Gen(desc) => {
                self.gen_regs(desc).ctrl_mut().update(|ctrl| ctrl.set_enable(true));
                if let Some(index) = desc.gpclk {
                    self.controller().gpclk_oe_ctrl_mut().update(|oe| oe.set_enabled(index, true));
                }
                Ok(())
            }
        }
    }

    fn hw_off(&mut self, id: ClockId) {
        match id.kind() {
            // Linux's `rp1_pll_core_off` writes 0, which powers everything on. Linux never calls
            // it because the cores are critical, and neither does this driver.
            Kind::PllCore(pll) => self.pll_regs(pll).pwr_mut().write(pwr(PwrState::Off)),
            Kind::PllPrim(_) | Kind::VarSrc => {}
            Kind::PllPh(pll) => {
                self.pll_regs(pll).prim_mut().update(|prim| prim.set_phase_enable(false));
            }
            Kind::PllDiv { pll, offset } => {
                self.pll_div_regs(pll, offset).ctrl_mut().update(|ctrl| ctrl.set_rst(true));
            }
            Kind::Gen(desc) => {
                self.gen_regs(desc).ctrl_mut().update(|ctrl| ctrl.set_enable(false));
                if let Some(index) = desc.gpclk {
                    self.controller().gpclk_oe_ctrl_mut().update(|oe| oe.set_enabled(index, false));
                }
            }
        }
    }

    /// Powers a PLL core on and waits for it to lock (`rp1_pll_core_on`).
    async fn pll_core_on(&mut self, pll: Pll) -> Result<(), Status> {
        let mut regs = self.pll_regs(pll);
        if !regs.cs().read().lock() {
            // Reset to a known state: 1 GHz from the 50 MHz crystal.
            regs.pwr_mut().write(pwr(PwrState::Off));
            regs.fbdiv_int_mut().update(|fbdiv| fbdiv.set_fbdiv_int(20));
            regs.fbdiv_frac_mut().update(|fbdiv| fbdiv.set_fbdiv_frac(0));
            regs.cs_mut().update(|cs| cs.set_refdiv(1));
        }
        let fractional = regs.fbdiv_frac().read().fbdiv_frac() != 0;
        regs.pwr_mut().write(pwr(PwrState::On { fractional }));
        self.wait_for_lock(pll).await
    }

    /// Waits until a PLL is locked, yielding to other tasks between checks.
    async fn wait_for_lock(&mut self, pll: Pll) -> Result<(), Status> {
        let deadline = zx::MonotonicInstant::after(LOCK_TIMEOUT);
        loop {
            if self.pll_regs(pll).cs().read().lock() {
                return Ok(());
            }
            if zx::MonotonicInstant::get() >= deadline {
                error!("{} didn't lock", pll.core().name());
                return Err(Status::TIMED_OUT);
            }
            fasync::yield_now().await;
        }
    }

    // Rates.

    fn input_rate(&mut self, input: Input) -> Result<u64, Status> {
        match input {
            Input::Xosc => Ok(XOSC_HZ),
            Input::Clock(clock) => self.rate(clock),
            Input::Gpio(_) | Input::None => Err(Status::NOT_SUPPORTED),
        }
    }

    /// The rate of a clock, computed from the registers (`recalc_rate` in Linux).
    pub fn rate(&mut self, id: ClockId) -> Result<u64, Status> {
        if let Kind::VarSrc = id.kind() {
            return Ok(self.varsrc_hz[id as usize]);
        }
        let input = self.input(id);
        let parent_hz = self.input_rate(input)?;
        match id.kind() {
            Kind::PllCore(pll) => {
                let config = self.core_config(pll);
                // Linux ignores the reference divider, which it keeps at 1.
                let refdiv = self.pll_regs(pll).cs().read().refdiv().max(1);
                Ok(config.rate(parent_hz) / u64::from(refdiv))
            }
            Kind::PllPrim(pll) => {
                let prim = self.pll_regs(pll).prim().read();
                rate::prim_rate(parent_hz, prim.div1(), prim.div2()).ok_or_else(|| {
                    error!("{} has a zero post-divider", id.name());
                    Status::BAD_STATE
                })
            }
            Kind::PllPh(_) => Ok(parent_hz / 2),
            Kind::PllDiv { pll, offset } => {
                let div = self.pll_div_regs(pll, offset).ctrl().read().div();
                Ok(rate::pll_div_rate(parent_hz, div))
            }
            Kind::Gen(desc) => Ok(self.gen_div(desc).rate(parent_hz)),
            Kind::VarSrc => unreachable!(),
        }
    }

    fn core_config(&mut self, pll: Pll) -> CoreConfig {
        let regs = self.pll_regs(pll);
        CoreConfig {
            fbdiv_int: regs.fbdiv_int().read().fbdiv_int(),
            fbdiv_frac: regs.fbdiv_frac().read().fbdiv_frac(),
        }
    }

    fn gen_div(&mut self, desc: &GenDesc) -> GenDiv {
        let regs = self.gen_regs(desc);
        let div_int = regs.div_int().read().div_int();
        let div_frac = if desc.has_frac { regs.div_frac().read().div_frac() } else { 0 };
        GenDiv::from_registers(div_int, div_frac)
    }

    /// The highest rate a clock supports that doesn't exceed `hz`.
    pub fn query_supported_rate(&mut self, id: ClockId, hz: u64) -> Result<u64, Status> {
        self.plan(id, hz, Round::Down).map(|(_, rate)| rate)
    }

    /// Sets a clock to the rate closest to `hz` that it supports. A generator may switch to
    /// another input, and `clk_i2s` may retune the audio PLL, as in Linux.
    pub async fn set_rate(&mut self, id: ClockId, hz: u64) -> Result<(), Status> {
        let (plan, _) = self.plan(id, hz, Round::Nearest).map_err(|status| match status {
            Status::OUT_OF_RANGE => Status::INVALID_ARGS,
            status => status,
        })?;
        match plan {
            Plan::Nothing => Ok(()),
            Plan::Core { pll, config } => self.set_core(pll, config).await,
            Plan::Prim { pll, div1, div2 } => {
                self.set_prim(pll, div1, div2);
                Ok(())
            }
            Plan::PllDiv { pll, offset, div } => {
                self.set_pll_div(pll, offset, div);
                Ok(())
            }
            Plan::Gen { desc, index, div, audio } => {
                if let Some((core, div1, div2)) = audio {
                    self.set_core(Pll::Audio, core).await?;
                    self.set_prim(Pll::Audio, div1, div2);
                }
                let mut regs = self.gen_regs(desc);
                regs.div_int_mut().update(|reg| reg.set_div_int(div.int()));
                if desc.has_frac {
                    regs.div_frac_mut().update(|reg| reg.set_div_frac(div.frac()));
                }
                if self.gen_input_index(desc) != index {
                    self.switch_input(id, desc, index).await?;
                }
                Ok(())
            }
            Plan::VarSrc { id, hz } => {
                self.varsrc_hz[id as usize] = hz;
                Ok(())
            }
        }
    }

    /// Chooses how to give a clock a rate (`round_rate` and `determine_rate` in Linux), and the
    /// rate that gives. Fails with `OUT_OF_RANGE` if no supported rate fits `round`.
    fn plan(&mut self, id: ClockId, hz: u64, round: Round) -> Result<(Plan, u64), Status> {
        fn fits<T>(found: Option<T>) -> Result<T, Status> {
            found.ok_or(Status::OUT_OF_RANGE)
        }
        if let Kind::VarSrc = id.kind() {
            return Ok((Plan::VarSrc { id, hz }, hz));
        }
        if let Kind::Gen(desc) = id.kind() {
            return fits(self.plan_gen(id, desc, hz, round));
        }
        let input = self.input(id);
        let parent_hz = self.input_rate(input)?;
        match id.kind() {
            Kind::PllCore(pll) => {
                let (config, rate) = fits(rate::core_config(hz, parent_hz, round))?;
                Ok((Plan::Core { pll, config }, rate))
            }
            Kind::PllPrim(pll) => {
                let (div1, div2, rate) = fits(rate::prim_dividers(hz, parent_hz, round))?;
                Ok((Plan::Prim { pll, div1, div2 }, rate))
            }
            // A fixed divider. Linux accepts any rate here, and keeps the one it has.
            Kind::PllPh(_) => {
                let rate = parent_hz / 2;
                fits((round == Round::Nearest || rate <= hz).then_some((Plan::Nothing, rate)))
            }
            Kind::PllDiv { pll, offset } => {
                let (div, rate) = fits(rate::pll_div(hz, parent_hz, round))?;
                Ok((Plan::PllDiv { pll, offset, div }, rate))
            }
            Kind::Gen(_) | Kind::VarSrc => unreachable!(),
        }
    }

    /// Chooses the input and divider of a generator (`rp1_clock_determine_rate`).
    fn plan_gen(
        &mut self,
        id: ClockId,
        desc: &'static GenDesc,
        hz: u64,
        round: Round,
    ) -> Option<(Plan, u64)> {
        if desc.no_reparent {
            let index = self.gen_input_index(desc);
            if let Some(found) = self.plan_gen_input(id, desc, index, hz, round) {
                return Some(found);
            }
        }
        let mut best: Option<(Plan, u64)> = None;
        for index in 0..desc.inputs.len() {
            let Some((plan, rate)) = self.plan_gen_input(id, desc, index, hz, round) else {
                continue;
            };
            if best.as_ref().is_none_or(|(_, best)| rate.abs_diff(hz) < best.abs_diff(hz)) {
                best = Some((plan, rate));
                if rate == hz {
                    break;
                }
            }
        }
        best
    }

    /// Chooses the divider of a generator from one input (`rp1_clock_choose_div_and_prate`).
    fn plan_gen_input(
        &mut self,
        id: ClockId,
        desc: &'static GenDesc,
        index: usize,
        hz: u64,
        round: Round,
    ) -> Option<(Plan, u64)> {
        let limits = GenLimits {
            has_frac: desc.has_frac,
            div_int_max: desc.div_int_max,
            max_hz: desc.max_hz,
        };
        let input = desc.inputs[index];
        // `clk_i2s` sets the rate of its parent (`CLK_SET_RATE_PARENT`): Linux retunes the
        // audio PLL for it.
        if id == ClockId::ClkI2s && input == Input::Clock(ClockId::PllAudio) {
            let AudioPath { core, core_hz, audio_hz, i2s_hz } =
                rate::audio_path(hz, XOSC_HZ, round)?;
            let (div1, div2, audio_hz) = rate::prim_dividers(audio_hz, core_hz, Round::Nearest)?;
            let (div, rate) = rate::gen_div(i2s_hz, audio_hz, limits, Round::Nearest)?;
            if round == Round::Down && rate > hz {
                return None;
            }
            return Some((Plan::Gen { desc, index, div, audio: Some((core, div1, div2)) }, rate));
        }
        let parent_hz = self.input_rate(input).ok()?;
        let (div, rate) = rate::gen_div(hz, parent_hz, limits, round)?;
        Some((Plan::Gen { desc, index, div, audio: None }, rate))
    }

    /// Programs a PLL core's feedback divider and waits for it to lock (`rp1_pll_core_set_rate`).
    async fn set_core(&mut self, pll: Pll, config: CoreConfig) -> Result<(), Status> {
        // Linux's clock framework doesn't call `set_rate` when the rate doesn't change. Don't
        // disturb a PLL that runs everything else for nothing.
        if self.core_config(pll) == config && self.pll_regs(pll).cs().read().refdiv() == 1 {
            return Ok(());
        }
        let mut regs = self.pll_regs(pll);
        regs.fbdiv_int_mut().update(|fbdiv| fbdiv.set_fbdiv_int(0));
        regs.fbdiv_frac_mut().update(|fbdiv| fbdiv.set_fbdiv_frac(0));
        regs.pwr_mut().write(pwr(PwrState::On { fractional: config.is_fractional() }));
        regs.fbdiv_int_mut().update(|fbdiv| fbdiv.set_fbdiv_int(config.fbdiv_int));
        regs.fbdiv_frac_mut().update(|fbdiv| fbdiv.set_fbdiv_frac(config.fbdiv_frac));
        // Linux ORs 1 into the reference divider, which gives 1 only if it was 0 or 1.
        regs.cs_mut().update(|cs| cs.set_refdiv(1));
        self.wait_for_lock(pll).await
    }

    /// Programs a PLL's post-dividers (`rp1_pll_set_rate`).
    fn set_prim(&mut self, pll: Pll, div1: u8, div2: u8) {
        self.pll_regs(pll).prim_mut().update(|prim| {
            prim.set_div1(div1);
            prim.set_div2(div2);
        });
    }

    /// Programs a secondary or tertiary divider (`rp1_pll_divider_set_rate`). The divider must
    /// be in reset while it changes.
    fn set_pll_div(&mut self, pll: Pll, offset: usize, div: u8) {
        let mut regs = self.pll_div_regs(pll, offset);
        let mut ctrl = regs.ctrl().read();
        // Linux takes the divider out of reset afterwards even if it was off. Leave it off.
        let was_off = ctrl.rst();
        ctrl.set_div(div);
        ctrl.set_rst(true);
        regs.ctrl_mut().write(ctrl);
        if !was_off {
            ctrl.set_rst(false);
            regs.ctrl_mut().write(ctrl);
        }
    }

    // Inputs.

    fn gen_desc(id: ClockId) -> Result<&'static GenDesc, Status> {
        match id.kind() {
            Kind::Gen(desc) => Ok(desc),
            _ => Err(Status::NOT_SUPPORTED),
        }
    }

    /// The number of inputs of a generator's muxes.
    pub fn num_inputs(&mut self, id: ClockId) -> Result<u32, Status> {
        Ok(Self::gen_desc(id)?.inputs.len() as u32)
    }

    /// The index of the input a generator runs from.
    pub fn input_index(&mut self, id: ClockId) -> Result<u32, Status> {
        let desc = Self::gen_desc(id)?;
        Ok(self.gen_input_index(desc) as u32)
    }

    /// Makes a generator run from another input. Its divider stays, so its rate changes.
    pub async fn set_input_index(&mut self, id: ClockId, index: u32) -> Result<(), Status> {
        let desc = Self::gen_desc(id)?;
        let index = index as usize;
        let Some(&input) = desc.inputs.get(index) else {
            return Err(Status::OUT_OF_RANGE);
        };
        if !matches!(input, Input::Xosc | Input::Clock(_)) {
            return Err(Status::NOT_SUPPORTED);
        }
        if self.gen_input_index(desc) == index {
            return Ok(());
        }
        self.switch_input(id, desc, index).await
    }

    /// Switches a generator's input. If the generator is enabled, the new input is enabled
    /// first and the old one disabled afterwards, as Linux's clock framework does.
    async fn switch_input(
        &mut self,
        id: ClockId,
        desc: &GenDesc,
        index: usize,
    ) -> Result<(), Status> {
        let enabled = self.count(id) > 0;
        let old = self.parent(id);
        let new = match desc.inputs[index] {
            Input::Clock(clock) => Some(clock),
            _ => None,
        };
        if enabled && let Some(new) = new {
            self.enable_chain(new).await?;
        }
        self.set_gen_input_index(desc, index);
        if enabled && let Some(old) = old {
            self.disable_chain(old);
        }
        Ok(())
    }
}

/// A view of the controller's registers that starts at a fixed offset, to place a register block
/// at the offset of one instance of it.
struct OffsetMmio<'a, M: Mmio> {
    mmio: &'a mut M,
    offset: usize,
}

impl<'a, M: Mmio> OffsetMmio<'a, M> {
    fn new(mmio: &'a mut M, offset: usize) -> Self {
        Self { mmio, offset }
    }

    fn resolve(&self, offset: usize) -> Result<usize, MmioError> {
        self.offset.checked_add(offset).ok_or(MmioError::OutOfRange)
    }
}

impl<M: Mmio> Mmio for OffsetMmio<'_, M> {
    fn len(&self) -> usize {
        self.mmio.len().saturating_sub(self.offset)
    }

    fn align_offset(&self, align: usize) -> usize {
        self.mmio.align_offset(align).wrapping_sub(self.offset) % align
    }

    fn try_load8(&self, offset: usize) -> Result<u8, MmioError> {
        self.mmio.try_load8(self.resolve(offset)?)
    }

    fn try_load16(&self, offset: usize) -> Result<u16, MmioError> {
        self.mmio.try_load16(self.resolve(offset)?)
    }

    fn try_load32(&self, offset: usize) -> Result<u32, MmioError> {
        self.mmio.try_load32(self.resolve(offset)?)
    }

    fn try_load64(&self, offset: usize) -> Result<u64, MmioError> {
        self.mmio.try_load64(self.resolve(offset)?)
    }

    fn try_store8(&mut self, offset: usize, value: u8) -> Result<(), MmioError> {
        let offset = self.resolve(offset)?;
        self.mmio.try_store8(offset, value)
    }

    fn try_store16(&mut self, offset: usize, value: u16) -> Result<(), MmioError> {
        let offset = self.resolve(offset)?;
        self.mmio.try_store16(offset, value)
    }

    fn try_store32(&mut self, offset: usize, value: u32) -> Result<(), MmioError> {
        let offset = self.resolve(offset)?;
        self.mmio.try_store32(offset, value)
    }

    fn try_store64(&mut self, offset: usize, value: u64) -> Result<(), MmioError> {
        let offset = self.resolve(offset)?;
        self.mmio.try_store64(offset, value)
    }

    fn write_barrier(&self) {
        self.mmio.write_barrier()
    }

    fn read_barrier(&self) {
        self.mmio.read_barrier()
    }
}

/// The power controls of a PLL.
enum PwrState {
    /// Everything powered down.
    Off,
    /// Everything powered up, except the delta-sigma modulator for an integer feedback divider.
    On { fractional: bool },
}

fn pwr(state: PwrState) -> PllPwr {
    let mut pwr = PllPwr::default();
    match state {
        PwrState::Off => {
            pwr.set_pd(true);
            pwr.set_dacpd(true);
            pwr.set_dsmpd(true);
            pwr.set_postdivpd(true);
            pwr.set_four_phase_pd(true);
            pwr.set_vcopd(true);
        }
        PwrState::On { fractional } => pwr.set_dsmpd(!fractional),
    }
    pwr
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::{GenCtrl, PLL_SEC_OFFSET};
    use mmio::Register;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    type Tree = ClockTree<MmioRegion<VmoMemory>>;

    const SYS: usize = 0x8000;
    const AUDIO: usize = 0xc000;
    const VIDEO: usize = 0x10000;
    const LOCK: u32 = 1 << 31;
    const PWR_DSMPD: u32 = 1 << 2;
    const RST: u32 = 1 << 16;
    const IMPL: u32 = 1 << 31;
    const ENABLE: u32 = 1 << 11;

    fn tree() -> Tree {
        let vmo = zx::Vmo::create(CONTROLLER_SIZE as u64).unwrap();
        let mmio =
            VmoMapping::map_with_cache_policy(0, CONTROLLER_SIZE, vmo, zx::CachePolicy::Cached)
                .unwrap();
        Tree::new(mmio).unwrap()
    }

    fn read(tree: &Tree, offset: usize) -> u32 {
        tree.mmio.load32(offset)
    }

    fn write(tree: &mut Tree, offset: usize, value: u32) {
        tree.mmio.store32(offset, value)
    }

    fn gen_offset(id: ClockId) -> usize {
        ClockTree::<MmioRegion<VmoMemory>>::gen_desc(id).unwrap().offset
    }

    /// Selects input `index` of a generator without a glitchless mux.
    fn select_aux(tree: &mut Tree, id: ClockId, index: u32) {
        let offset = gen_offset(id);
        let mut ctrl = GenCtrl::default();
        ctrl.set_auxsrc(index as u8);
        write(tree, offset, ctrl.to_raw());
        write(tree, offset + 0xc, 1 << SRC_AUX);
    }

    /// The registers as the firmware leaves them: all PLLs locked, the system PLL at 1 GHz with
    /// `pll_sys` at 200 MHz, the audio PLL at 1.536 GHz with `pll_audio` at 61.44 MHz, the video
    /// PLL at 1 GHz without post-dividers, all secondary dividers in reset, and `clk_sys` at
    /// 200 MHz from `pll_sys`.
    fn boot_state(tree: &mut Tree) {
        for (pll, fbdiv_int, fbdiv_frac, prim, sec) in [
            (SYS, 20, 0, (5 << 16) | (1 << 12), 8),
            (AUDIO, 30, 12_079_596, (5 << 16) | (5 << 12), 10),
            (VIDEO, 20, 0, 0, 8),
        ] {
            write(tree, pll, LOCK | 1);
            write(tree, pll + 0x4, if fbdiv_frac == 0 { PWR_DSMPD } else { 0 });
            write(tree, pll + 0x8, fbdiv_int);
            write(tree, pll + 0xc, fbdiv_frac);
            write(tree, pll + 0x10, prim);
            write(tree, pll + PLL_SEC_OFFSET, IMPL | RST | (sec << 8));
        }
        let clk_sys = gen_offset(ClockId::ClkSys);
        write(tree, clk_sys, 2);
        write(tree, clk_sys + 0x4, 1);
        write(tree, clk_sys + 0xc, 1 << 2);
    }

    #[fuchsia::test]
    fn rates_from_registers() {
        let mut tree = tree();
        boot_state(&mut tree);
        assert_eq!(tree.rate(ClockId::PllSysCore), Ok(1_000_000_000));
        assert_eq!(tree.rate(ClockId::PllSys), Ok(200_000_000));
        assert_eq!(tree.rate(ClockId::PllSysPriPh), Ok(100_000_000));
        assert_eq!(tree.rate(ClockId::PllSysSec), Ok(125_000_000));
        assert_eq!(tree.rate(ClockId::ClkSys), Ok(200_000_000));
        assert!(tree.rate(ClockId::PllAudio).unwrap().abs_diff(61_440_000) <= 1);
        // The video PLL's post-dividers are 0.
        assert_eq!(tree.rate(ClockId::PllVideo), Err(Status::BAD_STATE));
    }

    #[fuchsia::test]
    async fn critical_clocks_stay_enabled() {
        let mut tree = tree();
        boot_state(&mut tree);
        tree.enable_critical().await;
        assert!(tree.is_enabled(ClockId::PllSysCore));
        // `clk_sys` holds `pll_sys`, which holds the core.
        assert_eq!(tree.count(ClockId::ClkSys), 1);
        assert_eq!(tree.count(ClockId::PllSys), 1);
        assert_eq!(tree.count(ClockId::PllSysCore), 2);
        assert_eq!(tree.disable(ClockId::ClkSys), Err(Status::BAD_STATE));
        assert_eq!(tree.disable(ClockId::PllAudioCore), Err(Status::BAD_STATE));
    }

    #[fuchsia::test]
    async fn enable_and_disable_ancestors() {
        let mut tree = tree();
        boot_state(&mut tree);
        tree.enable_critical().await;
        // clk_eth from pll_sys_sec, which is in reset.
        select_aux(&mut tree, ClockId::ClkEth, 0);
        let eth = gen_offset(ClockId::ClkEth);

        tree.enable(ClockId::ClkEth).await.unwrap();
        assert_ne!(read(&tree, eth) & ENABLE, 0);
        assert_eq!(read(&tree, SYS + PLL_SEC_OFFSET) & RST, 0);
        tree.enable(ClockId::ClkEth).await.unwrap();
        assert_eq!(tree.count(ClockId::PllSysSec), 1);

        tree.disable(ClockId::ClkEth).unwrap();
        assert_ne!(read(&tree, eth) & ENABLE, 0);
        tree.disable(ClockId::ClkEth).unwrap();
        assert_eq!(read(&tree, eth) & ENABLE, 0);
        assert_ne!(read(&tree, SYS + PLL_SEC_OFFSET) & RST, 0);
        assert_eq!(tree.count(ClockId::PllSysCore), 2);
        assert_eq!(tree.disable(ClockId::ClkEth), Err(Status::BAD_STATE));
    }

    #[fuchsia::test]
    async fn general_purpose_clock_output_enable() {
        let mut tree = tree();
        boot_state(&mut tree);
        select_aux(&mut tree, ClockId::ClkGp3, 0);
        tree.enable(ClockId::ClkGp3).await.unwrap();
        assert_eq!(read(&tree, 0), 1 << 3);
        tree.disable(ClockId::ClkGp3).unwrap();
        assert_eq!(read(&tree, 0), 0);
    }

    #[fuchsia::test]
    async fn set_rate_chooses_input() {
        let mut tree = tree();
        boot_state(&mut tree);
        select_aux(&mut tree, ClockId::ClkEth, 1);
        // pll_sys_sec gives 125 MHz exactly; pll_sys (200 MHz) doesn't.
        tree.set_rate(ClockId::ClkEth, 125_000_000).await.unwrap();
        assert_eq!(tree.input_index(ClockId::ClkEth), Ok(0));
        assert_eq!(tree.rate(ClockId::ClkEth), Ok(125_000_000));
        assert_eq!(tree.set_rate(ClockId::ClkEth, 400_000_000).await, Err(Status::INVALID_ARGS));
    }

    #[fuchsia::test]
    async fn set_rate_moves_references() {
        let mut tree = tree();
        boot_state(&mut tree);
        tree.enable_critical().await;
        // clk_eth enabled from pll_sys, then moved to pll_sys_sec.
        select_aux(&mut tree, ClockId::ClkEth, 1);
        tree.enable(ClockId::ClkEth).await.unwrap();
        assert_eq!(tree.count(ClockId::PllSys), 2);
        tree.set_rate(ClockId::ClkEth, 125_000_000).await.unwrap();
        assert_eq!(tree.count(ClockId::PllSys), 1);
        assert_eq!(tree.count(ClockId::PllSysSec), 1);
        assert_eq!(read(&tree, SYS + PLL_SEC_OFFSET) & RST, 0);
    }

    #[fuchsia::test]
    async fn set_input() {
        let mut tree = tree();
        boot_state(&mut tree);
        assert_eq!(tree.num_inputs(ClockId::ClkUart), Ok(9));
        tree.set_input_index(ClockId::ClkUart, 2).await.unwrap();
        assert_eq!(tree.input_index(ClockId::ClkUart), Ok(2));
        assert_eq!(tree.set_input_index(ClockId::ClkUart, 9).await, Err(Status::OUT_OF_RANGE));
        // A GPIO input.
        assert_eq!(tree.set_input_index(ClockId::ClkUart, 3).await, Err(Status::NOT_SUPPORTED));
        assert_eq!(tree.num_inputs(ClockId::PllSys), Err(Status::NOT_SUPPORTED));
    }

    #[fuchsia::test]
    async fn clk_sys_glitchless_mux() {
        let mut tree = tree();
        boot_state(&mut tree);
        let clk_sys = gen_offset(ClockId::ClkSys);
        tree.set_input_index(ClockId::ClkSys, 0).await.unwrap();
        assert_eq!(read(&tree, clk_sys) & 0x3, 0);
        // Index 1 selects the auxiliary mux, which has no inputs.
        assert_eq!(tree.set_input_index(ClockId::ClkSys, 1).await, Err(Status::NOT_SUPPORTED));
    }

    #[fuchsia::test]
    async fn set_core_rate() {
        let mut tree = tree();
        boot_state(&mut tree);
        // Unchanged: nothing is written.
        write(&mut tree, SYS + 0x4, 0xdead);
        tree.set_rate(ClockId::PllSysCore, 1_000_000_000).await.unwrap();
        assert_eq!(read(&tree, SYS + 0x4), 0xdead);

        tree.set_rate(ClockId::PllSysCore, 1_200_000_000).await.unwrap();
        assert_eq!(read(&tree, SYS + 0x8), 24);
        assert_eq!(read(&tree, SYS + 0xc), 0);
        assert_eq!(read(&tree, SYS + 0x4), PWR_DSMPD);
        assert_eq!(tree.rate(ClockId::PllSysCore), Ok(1_200_000_000));
        assert_eq!(
            tree.set_rate(ClockId::PllSysCore, 100_000_000).await,
            Err(Status::INVALID_ARGS)
        );
    }

    #[fuchsia::test]
    async fn pll_div_rate_keeps_reset() {
        let mut tree = tree();
        boot_state(&mut tree);
        tree.set_rate(ClockId::PllSysSec, 100_000_000).await.unwrap();
        assert_eq!(read(&tree, SYS + PLL_SEC_OFFSET), IMPL | RST | (10 << 8));
        tree.enable(ClockId::PllSysSec).await.unwrap();
        tree.set_rate(ClockId::PllSysSec, 125_000_000).await.unwrap();
        assert_eq!(read(&tree, SYS + PLL_SEC_OFFSET), IMPL | (8 << 8));
    }

    #[fuchsia::test]
    async fn i2s_retunes_audio_pll() {
        let mut tree = tree();
        boot_state(&mut tree);
        select_aux(&mut tree, ClockId::ClkI2s, 0);
        // 48 kHz * 64. The crystal can't give it; the audio PLL can.
        tree.set_rate(ClockId::ClkI2s, 3_072_000).await.unwrap();
        assert_eq!(tree.input_index(ClockId::ClkI2s), Ok(1));
        assert!(tree.rate(ClockId::ClkI2s).unwrap().abs_diff(3_072_000) <= 1);
        assert_ne!(read(&tree, AUDIO + 0x8), 30);
    }

    #[fuchsia::test]
    fn query_supported_rate_rounds_down() {
        let mut tree = tree();
        boot_state(&mut tree);
        // clk_uart can run from pll_sys_pri_ph (100 MHz) or xosc (50 MHz). 100 MHz / 3 is the
        // nearest to 30 MHz but above it; 100 MHz / 4 and 50 MHz / 2 aren't.
        assert_eq!(tree.query_supported_rate(ClockId::ClkUart, 30_000_000), Ok(25_000_000));
        assert_eq!(
            tree.query_supported_rate(ClockId::PllSysSec, 50_000_000),
            Err(Status::OUT_OF_RANGE)
        );
        assert_eq!(tree.query_supported_rate(ClockId::PllSysPriPh, 100_000_000), Ok(100_000_000));
        assert_eq!(
            tree.query_supported_rate(ClockId::PllSysPriPh, 99_999_999),
            Err(Status::OUT_OF_RANGE)
        );
    }

    #[fuchsia::test]
    async fn variable_source() {
        let mut tree = tree();
        boot_state(&mut tree);
        tree.set_rate(ClockId::Mipi0DsiByteclk, 75_000_000).await.unwrap();
        assert_eq!(tree.rate(ClockId::Mipi0DsiByteclk), Ok(75_000_000));
        // clk_mipi0_dpi from the byte clock.
        select_aux(&mut tree, ClockId::ClkMipi0Dpi, 3);
        write(&mut tree, gen_offset(ClockId::ClkMipi0Dpi) + 0x4, 3);
        assert_eq!(tree.rate(ClockId::ClkMipi0Dpi), Ok(25_000_000));
    }

    #[fuchsia::test]
    async fn pll_lock_timeout() {
        let mut tree = tree();
        // The PLL never locks.
        assert_eq!(tree.enable(ClockId::PllVideoCore).await, Err(Status::TIMED_OUT));
        assert_eq!(tree.count(ClockId::PllVideoCore), 0);
        // Reset to 1 GHz, then powered off again.
        assert_eq!(read(&tree, VIDEO + 0x8), 20);
        assert_eq!(read(&tree, VIDEO + 0x4), 0x3f);
    }
}

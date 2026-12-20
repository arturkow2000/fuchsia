// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The BCM2712 pin controllers (brcm,bcm2712*-pinctrl), which select the function and pull of the
//! pins of the GPIO controller next to them.
//!
//! Each pin has a 4-bit function select and a 2-bit pull, packed into words of function selects and
//! words of pulls ([`crate::registers::PinctrlMux`] and [`crate::registers::PinctrlPad`]), at positions that differ
//! between the chip's steppings. The layout follows the Raspberry Pi Linux kernel's
//! `drivers/pinctrl/bcm/pinctrl-bcm2712.c`.

pub mod pin;
mod tables;

use crate::pinctrl::pin::{Function, FunctionNumber, PinDesc};
use crate::registers::{PINCTRL_WORDS, PadPull, PinctrlRegs};
use mmio::Mmio;
use zx::Status;

#[derive(Debug)]
pub enum ControllerVariant {
    /// brcm,bcm2712-pinctrl
    /// brcm,bcm2712c0-pinctrl
    C0,
    /// brcm,bcm2712-aon-pinctrl
    /// brcm,bcm2712c0-aon-pinctrl
    C0AON,
    /// brcm,bcm2712d0-pinctrl
    D0,
    /// brcm,bcm2712d0-aon-pinctrl
    D0AON,
}

impl ControllerVariant {
    pub fn from_compatible(compatible: &str) -> Option<Self> {
        match compatible {
            "brcm,bcm2712-pinctrl" | "brcm,bcm2712c0-pinctrl" => Some(Self::C0),
            "brcm,bcm2712-aon-pinctrl" | "brcm,bcm2712c0-aon-pinctrl" => Some(Self::C0AON),
            "brcm,bcm2712d0-pinctrl" => Some(Self::D0),
            "brcm,bcm2712d0-aon-pinctrl" => Some(Self::D0AON),
            _ => None,
        }
    }

    fn table(&self) -> &'static [Option<PinDesc>] {
        match self {
            Self::C0 => tables::C0,
            Self::C0AON => tables::C0_AON,
            Self::D0 => tables::D0,
            Self::D0AON => tables::D0_AON,
        }
    }
}

pub struct Pinctrl<M> {
    regs: PinctrlRegs<M>,
    pins: &'static [Option<PinDesc>],
}

impl<M: Mmio> Pinctrl<M> {
    /// Creates the pin controller.
    pub fn new(mmio: M, variant: ControllerVariant) -> Result<Self, Status> {
        let pins = variant.table();
        let words = pins
            .iter()
            .flatten()
            .flat_map(|p| [p.mux.map(|f| f.word), p.pad.map(|f| f.word)])
            .flatten()
            .map(|word| word + 1)
            .max()
            .unwrap_or(0);
        assert!(words <= PINCTRL_WORDS);
        if mmio.len() < words * 4 {
            return Err(Status::OUT_OF_RANGE);
        }
        Ok(Self { regs: PinctrlRegs::new(mmio), pins })
    }

    #[cfg(test)]
    pub(crate) fn mmio(&self) -> &M {
        &self.regs.mmio
    }

    #[cfg(test)]
    pub(crate) fn mmio_mut(&mut self) -> &mut M {
        &mut self.regs.mmio
    }

    /// Returns the number of pin numbers in the controller's table, including gaps.
    pub fn pin_count(&self) -> u32 {
        self.pins.len() as u32
    }

    /// Returns description of the pin numbered `pin`, if the controller has it.
    pub fn pin(&self, pin: u32) -> Option<&'static PinDesc> {
        self.pins.get(usize::try_from(pin).ok()?)?.as_ref()
    }

    /// Returns the pull of `pin`, or [`None`] if it's unsupported.
    pub fn pull(&self, pin: &'static PinDesc) -> Option<PadPull> {
        let pad = pin.pad?;
        Some(self.regs.pad().read(pad.word).pull(pad.slot).into())
    }

    /// Sets the pull of `pin`.
    ///
    /// # Panics
    /// Panics when called on pin that does not support setting pull.
    /// Use [`PinDesc::supports_pull`].
    pub fn set_pull(&mut self, pin: &'static PinDesc, value: PadPull) {
        let pad = pin.pad.expect("pull was checked");
        self.regs.pad_mut().update(pad.word, |r| r.set_pull(pad.slot, value));
    }

    /// Returns the function of `pin`.
    pub fn function(&self, pin: &'static PinDesc) -> Function {
        let number = match pin.mux {
            Some(mux) => self.regs.mux().read(mux.word).function(mux.slot),
            None => 0,
        };
        Function {
            pin,
            // panic unreachable: function select is 4-bit field.
            // TODO: that relation should be encoded in type system so this dead check isn't needed
            number: FunctionNumber::new(number).expect("number in range"),
        }
    }

    /// Sets the function of `pin`.
    pub fn set_function(&mut self, pin: &'static PinDesc, number: FunctionNumber) {
        let Some(mux) = pin.mux else {
            return;
        };
        self.regs.mux_mut().update(mux.word, |r| r.set_function(mux.slot, number.get()));
    }
}

#[cfg(test)]
mod tests {
    use crate::registers::{PINCTRL_FUNCTIONS_PER_WORD, PINCTRL_PULLS_PER_WORD};
    use crate::tests::{PINCTRL_SIZE, registers};

    use super::*;

    #[fuchsia::test]
    fn tables_fit_registers() {
        for variant in [
            ControllerVariant::C0,
            ControllerVariant::C0AON,
            ControllerVariant::D0,
            ControllerVariant::D0AON,
        ] {
            let pins = variant.table();
            for (number, pin) in pins.iter().enumerate() {
                let Some(pin) = pin else { continue };
                if let Some(mux) = pin.mux {
                    assert!(mux.word < PINCTRL_WORDS, "{variant:?} pin {number}");
                    assert!(mux.slot < PINCTRL_FUNCTIONS_PER_WORD, "{variant:?} pin {number}");
                }
                if let Some(pad) = pin.pad {
                    assert!(pad.word < PINCTRL_WORDS, "{variant:?} pin {number}");
                    assert!(pad.slot < PINCTRL_PULLS_PER_WORD, "{variant:?} pin {number}");
                }
            }
        }
    }

    #[fuchsia::test]
    fn pinctrl_variants() {
        assert!(Pinctrl::new(registers(PINCTRL_SIZE), ControllerVariant::D0AON).is_ok());
        // The C0 main pin controller has 12 words of registers.
        assert_eq!(
            Pinctrl::new(registers(0x20), ControllerVariant::C0).err(),
            Some(Status::OUT_OF_RANGE)
        );
    }
}

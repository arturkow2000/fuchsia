// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use arrayvec::ArrayVec;
use bitfield::{Bit, BitMut};
use mmio::Mmio;
use zx::Status;

use crate::registers::{BANK_SIZE, Data, GpioRegs, MAX_BANKS, PINS_PER_BANK};

pub type BankWidths = ArrayVec<u32, MAX_BANKS>;

#[derive(Debug, Clone, Copy)]
pub struct PinLocation {
    bank: usize,
    bit: usize,
}

pub struct Gpio<M> {
    regs: GpioRegs<M>,
    bank_widths: BankWidths,
    dat_shadow_copy: [u32; MAX_BANKS],
}

impl<M: Mmio> Gpio<M> {
    pub fn new(mmio: M, bank_widths: BankWidths) -> Result<Self, Status> {
        let banks = (mmio.len() / BANK_SIZE).min(MAX_BANKS);
        if bank_widths.len() > banks || bank_widths.iter().any(|w| *w > PINS_PER_BANK) {
            return Err(Status::INVALID_ARGS);
        }
        let regs = GpioRegs::new(mmio);
        let dat_shadow_copy = core::array::from_fn(|bank| {
            if bank < bank_widths.len() { regs.data().read(bank).0 } else { 0 }
        });
        Ok(Self { regs, bank_widths, dat_shadow_copy })
    }

    #[cfg(test)]
    pub(crate) fn mmio(&self) -> &M {
        &self.regs.mmio
    }

    #[cfg(test)]
    pub(crate) fn mmio_mut(&mut self) -> &mut M {
        &mut self.regs.mmio
    }

    #[cfg(test)]
    pub(crate) fn update_dat_shadow(&mut self) {
        self.dat_shadow_copy = core::array::from_fn(|bank| {
            if bank < self.bank_widths.len() { self.regs.data().read(bank).0 } else { 0 }
        });
    }

    pub fn locate(&self, pin: u32) -> Option<PinLocation> {
        let bank = usize::try_from(pin / PINS_PER_BANK).ok()?;
        let width = self.bank_widths.get(bank)?;
        if pin % PINS_PER_BANK >= *width {
            return None;
        }
        let bit = usize::try_from(pin % PINS_PER_BANK).ok()?;
        Some(PinLocation { bank, bit })
    }

    /// Returns the number of pin numbers the banks span, including the ones past a bank's width.
    pub fn pin_count(&self) -> u32 {
        self.bank_widths.len() as u32 * PINS_PER_BANK
    }

    pub fn is_input(&self, pin: PinLocation) -> bool {
        let PinLocation { bank, bit } = pin;
        self.regs.iodir().read(bank).bit(bit)
    }

    pub fn read(&self, pin: PinLocation) -> bool {
        let PinLocation { bank, bit } = pin;
        self.regs.data().read(bank).bit(bit)
    }

    pub fn set_as_input(&mut self, pin: PinLocation) {
        let PinLocation { bank, bit } = pin;
        self.regs.iodir_mut().update(bank, |r| r.set_bit(bit, true));
    }

    pub fn set_as_output(&mut self, pin: PinLocation, level: bool) {
        let PinLocation { bank, bit } = pin;
        // Set the level before enabling the output, so it doesn't glitch.
        self.write(pin, level);
        self.regs.iodir_mut().update(bank, |r| r.set_bit(bit, false));
    }

    pub fn write(&mut self, pin: PinLocation, level: bool) {
        let PinLocation { bank, bit } = pin;
        // Use shadow copy of the register. It's unknown if this is needed, that depends on how the
        // hardware handles data register reads when in output mode
        // - if it reads from the latch, we're fine
        // - if it reads the actual state of the physical line, we're in trouble - open-drain output
        //   can be externally pulled low, then read-update-write cycle would cause the output
        //   to become actively driven low by the SoC.
        //
        // We follow what Linux driver does. But, as this behavior comes from Linux's generic gpio
        // framework and the driver does not say a word about actual hardware behavior, we're not
        // sure this is really needed.
        //
        // A hardware test would settle that, but it requires, first to find appropriate pin (RPI
        // header GPIOs are on RP1, not on-SoC controllers), second, manually pull down the line.
        //
        // Need qualified name because of unstable_name_collisions lint
        BitMut::set_bit(&mut self.dat_shadow_copy[bank], bit, level);
        self.regs.data_mut().write(bank, Data(self.dat_shadow_copy[bank]));
    }

    pub fn open_drain(&self, pin: PinLocation) -> bool {
        let PinLocation { bank, bit } = pin;
        self.regs.oden().read(bank).bit(bit)
    }

    pub fn set_open_drain(&mut self, pin: PinLocation, enable: bool) {
        let PinLocation { bank, bit } = pin;
        self.regs.oden_mut().update(bank, |r| r.set_bit(bit, enable));
    }
}

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the Broadcom STB GPIO controller.
//!
//! The controller is split into banks of up to 32 pins, each with its own set of registers. The
//! layout follows Linux's `drivers/gpio/gpio-brcmstb.c` (`GIO_*`). Each register holds one bit per
//! pin of its bank, which is accessed with `bitfield::{Bit, BitMut}`.

use fidl_next_fuchsia_hardware_pin::Pull;
use mmio::{register, register_block};

/// The distance in bytes between the registers of two consecutive banks (`GIO_BANK_SIZE`).
pub const BANK_SIZE: usize = 0x20;

/// The maximum number of banks the driver supports. The actual number is given by the size of the
/// MMIO region.
pub const MAX_BANKS: usize = 8;

/// The number of pins in a bank (some banks implement fewer).
pub const PINS_PER_BANK: u32 = 32;

register! {
    #[indexed_register(offset = 0x00, stride = BANK_SIZE, count = MAX_BANKS, mode = RW)]
    /// Open drain enable (`GIO_ODEN`): set for open drain, clear for push-pull.
    pub struct Oden(u32);

    #[indexed_register(offset = 0x04, stride = BANK_SIZE, count = MAX_BANKS, mode = RW)]
    /// Pin data (`GIO_DATA`): reads the pin levels and sets the output levels.
    pub struct Data(u32);

    #[indexed_register(offset = 0x08, stride = BANK_SIZE, count = MAX_BANKS, mode = RW)]
    /// Pin direction (`GIO_IODIR`): set for input, clear for output.
    pub struct Iodir(u32);
}

register_block! {
    pub struct GpioRegs<M> {
        pub oden: Oden,
        pub data: Data,
        pub iodir: Iodir,
    }
}

/// The number of 32-bit words of the largest pin controller register block (the C0 main one).
pub const PINCTRL_WORDS: usize = 12;

/// The number of function selects in a word of function selects.
pub const PINCTRL_FUNCTIONS_PER_WORD: usize = 8;
/// The number of pulls in a word of pulls.
pub const PINCTRL_PULLS_PER_WORD: usize = 15;

register! {
    #[indexed_register(offset = 0x00, stride = 4, count = PINCTRL_WORDS, mode = RW)]
    /// A word of function selects (`BCM2712_FSEL_MASK`): 4 bits per pin, the first in bits 3:0.
    pub struct PinctrlMux(u32) {
        pub u8, function, set_function: 3, 0, PINCTRL_FUNCTIONS_PER_WORD;
    }

    #[indexed_register(offset = 0x00, stride = 4, count = PINCTRL_WORDS, mode = RW)]
    /// A word of pulls (`BCM2712_PULL_MASK`): 2 bits per pin, the first in bits 1:0.
    pub struct PinctrlPad(u32) {
        pub u8, from into PadPull, pull, set_pull: 1, 0, PINCTRL_PULLS_PER_WORD;
    }
}

/// The pull of a pin, in a `PinctrlPad` (`BCM2712_PULL_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PadPull {
    None = 0,
    Down = 1,
    Up = 2,
    Reserved = 3,
}

impl From<u8> for PadPull {
    fn from(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Down,
            2 => Self::Up,
            _ => Self::Reserved,
        }
    }
}

impl From<PadPull> for u8 {
    fn from(value: PadPull) -> Self {
        value as u8
    }
}

impl TryFrom<Pull> for PadPull {
    type Error = ();

    fn try_from(value: Pull) -> Result<Self, ()> {
        match value {
            Pull::Down => Ok(Self::Down),
            Pull::Up => Ok(Self::Up),
            Pull::None => Ok(Self::None),
            Pull::BusHold => Err(()),
        }
    }
}

impl From<PadPull> for Pull {
    fn from(value: PadPull) -> Self {
        match value {
            // Report reserved as no pull, same as Linux.
            PadPull::None | PadPull::Reserved => Self::None,
            PadPull::Down => Self::Down,
            PadPull::Up => Self::Up,
        }
    }
}

register_block! {
    pub struct PinctrlRegs<M> {
        pub mux: PinctrlMux,
        pub pad: PinctrlPad,
    }
}

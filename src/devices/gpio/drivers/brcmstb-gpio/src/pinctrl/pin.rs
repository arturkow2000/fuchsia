// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use std::fmt;

use deranged::RangedU8;

/// Maximum number of known valid function.
pub const MAX_KNOWN_VALID_FUNCTION: u8 = 8;

/// Maximum function number possible on underlying hardware (4-bit field).
pub const MAX_POSSIBLE_HW_FUNCTION: u8 = 15;

// TODO: arbitrary_int would probably be better here.
/// Ranged integer type for function number.
pub type FunctionNumber = RangedU8<0, MAX_POSSIBLE_HW_FUNCTION>;

/// The position of a pin's function select: Linux's `MUX_BIT(word, slot)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MuxField {
    /// The index of the word of function selects.
    pub word: usize,
    /// The index of the function select in the word.
    pub slot: usize,
}

/// The position of a pin's pull: Linux's `pad_bit` of `(word, slot)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadField {
    /// The index of the word of pulls.
    pub word: usize,
    /// The index of the pull in the word.
    pub slot: usize,
}

/// A pin of a pin controller.
#[derive(Debug)]
pub struct PinDesc {
    /// The function select, if the function of the pin can be selected.
    pub mux: Option<MuxField>,
    /// The pull, if the pin has one.
    pub pad: Option<PadField>,
    /// The primary function of the pin. For pins that have mux ([`PinDesc::mux`] is [`Some`]), this
    /// is the name of function `0`.
    /// Pins without mux field have only one function.
    pub primary_function: &'static str,
    /// The names of the alternate functions 1 to 8 (`None` if unnamed).
    pub functions: [Option<&'static str>; MAX_KNOWN_VALID_FUNCTION as usize],
}

impl PinDesc {
    /// Check if the given function number is supported.
    pub fn function(&'static self, number: FunctionNumber) -> Option<Function> {
        match number.get() {
            0 => Some(Function { pin: self, number }),
            _ if number.get() as usize <= self.functions.len() && self.mux.is_some() => {
                Some(Function { pin: self, number })
            }
            _ => None,
        }
    }

    pub fn function_name(&self, number: FunctionNumber) -> Option<&'static str> {
        match number.get() {
            0 => Some(self.primary_function),
            number => match self.functions.get(number as usize - 1) {
                Some(name) => *name,
                None => None,
            },
        }
    }

    pub fn name_to_function(&'static self, name: &str) -> Option<Function> {
        // Don't allow converting altN names to function: we want these properties to hold
        // - don't allow setting unknown functions
        // - have 1-to-1 map between function name and number (e.g. converting name to number and
        //   back to name yields the same string)

        if name == self.primary_function {
            Some(Function { pin: self, number: FunctionNumber::MIN })
        } else {
            self.functions
                .iter()
                .position(|x| *x == Some(name))
                // `functions[i]` is alternate function `i + 1`.
                .and_then(|x| u8::try_from(x + 1).ok())
                .and_then(FunctionNumber::new)
                .and_then(|number| self.function(number))
        }
    }

    /// Check if pin supports configurable pull.
    pub fn supports_pull(&'static self) -> bool {
        self.pad.is_some()
    }
}

/// A function of a pin.
#[derive(Debug, Clone, Copy)]
pub struct Function {
    pub pin: &'static PinDesc,
    pub number: FunctionNumber,
}

impl fmt::Display for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = self.pin.function_name(self.number) {
            write!(f, "{name}")
        } else {
            // We don't allow setting unknown functions on gpio pins but if anyone else (e.g. bootloader)
            // has set an unknown/invalid (or undocumented) function report it as altN.
            write!(f, "alt{}", self.number.get())
        }
    }
}

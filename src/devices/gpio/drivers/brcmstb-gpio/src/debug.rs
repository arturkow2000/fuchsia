// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Logs the state of every pin, to check the hardware configuration the driver starts with.

use std::collections::BTreeMap;

use fdf_component::DriverError;
use fidl_fuchsia_hardware_pinimpl::Metadata as PinMetadata;
use log::{info, warn};
use mmio::Mmio;
use pdev::PlatformDevice;
use zx::Status;

use crate::gpio::Gpio;
use crate::pinctrl::Pinctrl;

/// Logs the function and pull of every pin of `pinctrl`, and the level of every pin of `gpio`, one
/// line per pin. The direction and drive type are logged only for pins in their GPIO function,
/// since they don't apply to the other functions.
///
/// Each line is a separate log record prefixed with `label`, so that it stays whole when logs
/// are written to serial in small chunks, and the lines of several controllers can be told apart.
/// The first line also names the pin controller `compatible`. Pins are labelled with their names
/// from `pin_names`, if they have one.
pub fn dump<G: Mmio, P: Mmio>(
    label: &str,
    compatible: &str,
    pin_names: &BTreeMap<u32, String>,
    gpio: &Gpio<G>,
    pinctrl: &Pinctrl<P>,
) {
    info!("{label}: pin state of {compatible}:");

    // Collect the columns of every pin first, to align them.
    let mut rows = Vec::new();
    for pin in 0..gpio.pin_count().max(pinctrl.pin_count()) {
        let location = gpio.locate(pin);
        let desc = pinctrl.pin(pin);
        if location.is_none() && desc.is_none() {
            continue;
        }

        let function = desc.map(|desc| pinctrl.function(desc));
        // Function 0 is the GPIO function of GPIO pins. A pin the pin controller lacks has no other.
        let is_gpio_function = function.is_none_or(|function| function.number.get() == 0);
        let gpio_function = location.filter(|_| is_gpio_function);
        let columns = [
            pin_names.get(&pin).map(|name| format!("({name})")).unwrap_or_default(),
            function.map(|function| format!("function={function}")).unwrap_or_default(),
            desc.and_then(|desc| pinctrl.pull(desc))
                .map(|pull| format!("pull={pull:?}"))
                .unwrap_or_default(),
            gpio_function
                .map(|location| if gpio.is_input(location) { "in" } else { "out" }.to_string())
                .unwrap_or_default(),
            location
                .map(|location| format!("level={}", u8::from(gpio.read(location))))
                .unwrap_or_default(),
            gpio_function
                .map(|location| {
                    if gpio.open_drain(location) { "open-drain" } else { "push-pull" }.to_string()
                })
                .unwrap_or_default(),
        ];
        rows.push((pin, columns));
    }

    let pin_width = rows.last().map_or(1, |(pin, _)| pin.to_string().len());
    let mut widths = [0; 6];
    for (_, columns) in &rows {
        for (width, column) in widths.iter_mut().zip(columns) {
            *width = (*width).max(column.len());
        }
    }
    for (pin, columns) in rows {
        let mut line = format!("{label}: pin {pin:>pin_width$}");
        for (width, column) in widths.iter().zip(&columns) {
            // Skip the columns that no pin has.
            if *width > 0 {
                line.push_str(&format!(" {column:width$}"));
            }
        }
        info!("{}", line.trim_end());
    }
}

/// Returns the names of the pins in the board's pin metadata, by pin number. Returns no names if
/// there is no pin metadata, or if it can't be read.
pub async fn pin_names(pdev: &impl PlatformDevice) -> BTreeMap<u32, String> {
    match pdev.get_typed_metadata::<PinMetadata>().await {
        Ok(metadata) => metadata
            .pins
            .into_iter()
            .flatten()
            .filter_map(|pin| Some((pin.pin?, pin.name?)))
            .collect(),
        Err(DriverError::Status(Status::NOT_FOUND)) => BTreeMap::new(),
        Err(e) => {
            warn!("Failed to read the pin names from the pin metadata: {e}");
            BTreeMap::new()
        }
    }
}

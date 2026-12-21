// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The RP1 peripherals that the driver publishes, from Linux's `arch/arm64/boot/dts/broadcom/rp1.dtsi`
//! and `include/dt-bindings/mfd/rp1.h` (rpi-6.12.y).
//!
//! The register offsets are relative to BAR 1, which is RP1 address 0xc0_4000_0000. Each region
//! is handed out as a slice of the BAR 1 VMO, so its offset has to be page aligned. The sizes are
//! the devicetree ones and are rounded up to pages.

use bind_fuchsia_raspberrypi_platform::{
    BIND_PLATFORM_DEV_DID_RP1_CLOCKS as DID_CLOCKS, BIND_PLATFORM_DEV_DID_RP1_DMA as DID_DMA,
    BIND_PLATFORM_DEV_DID_RP1_ETHERNET as DID_ETHERNET, BIND_PLATFORM_DEV_DID_RP1_GPIO as DID_GPIO,
    BIND_PLATFORM_DEV_DID_RP1_I2C as DID_I2C, BIND_PLATFORM_DEV_DID_RP1_PWM as DID_PWM,
    BIND_PLATFORM_DEV_DID_RP1_SPI as DID_SPI, BIND_PLATFORM_DEV_DID_RP1_UART as DID_UART,
    BIND_PLATFORM_DEV_DID_RP1_USB as DID_USB,
};

/// A register region of a peripheral.
#[derive(Debug)]
pub struct Region {
    pub name: &'static str,
    /// The offset in BAR 1.
    pub offset: u64,
    pub size: u64,
}

/// An interrupt of a peripheral.
#[derive(Debug)]
pub struct Irq {
    pub name: &'static str,
    /// The RP1 interrupt source (`RP1_INT_*`), which is also its MSI-X vector.
    pub source: u32,
}

/// A peripheral, published as a platform device with PID RP1.
#[derive(Debug)]
pub struct Peripheral {
    /// The name of the child node and of the composite node spec (`rp1-{name}`).
    pub name: &'static str,
    pub did: u32,
    pub instance: u32,
    pub regions: &'static [Region],
    pub irqs: &'static [Irq],
}

const fn region(name: &'static str, offset: u64, size: u64) -> Region {
    Region { name, offset, size }
}

const fn irq(name: &'static str, source: u32) -> Irq {
    Irq { name, source }
}

/// A peripheral with one region and at most one interrupt, both named after the peripheral.
macro_rules! simple {
    ($name:literal, $did:expr, $instance:literal, $offset:literal, $size:literal, $irq:literal) => {
        Peripheral {
            name: $name,
            did: $did,
            instance: $instance,
            regions: &[region($name, $offset, $size)],
            irqs: &[irq($name, $irq)],
        }
    };
}

pub const PERIPHERALS: &[Peripheral] = &[
    // The clocks have no interrupt that Linux uses.
    Peripheral {
        name: "clocks",
        did: DID_CLOCKS,
        instance: 0,
        regions: &[region("clocks", 0x18000, 0x10038)],
        irqs: &[],
    },
    Peripheral {
        name: "gpio",
        did: DID_GPIO,
        instance: 0,
        regions: &[
            region("gpio", 0xd0000, 0xc000),
            region("rio", 0xe0000, 0xc000),
            region("pads", 0xf0000, 0xc000),
        ],
        irqs: &[irq("bank0", 0), irq("bank1", 1), irq("bank2", 2)],
    },
    simple!("uart0", DID_UART, 0, 0x30000, 0x100, 25),
    simple!("uart1", DID_UART, 1, 0x34000, 0x100, 42),
    simple!("uart2", DID_UART, 2, 0x38000, 0x100, 43),
    simple!("uart3", DID_UART, 3, 0x3c000, 0x100, 44),
    simple!("uart4", DID_UART, 4, 0x40000, 0x100, 45),
    simple!("uart5", DID_UART, 5, 0x44000, 0x100, 46),
    simple!("spi0", DID_SPI, 0, 0x50000, 0x130, 19),
    simple!("spi1", DID_SPI, 1, 0x54000, 0x130, 20),
    simple!("spi2", DID_SPI, 2, 0x58000, 0x130, 21),
    simple!("spi3", DID_SPI, 3, 0x5c000, 0x130, 22),
    simple!("spi4", DID_SPI, 4, 0x60000, 0x130, 23),
    simple!("spi5", DID_SPI, 5, 0x64000, 0x130, 24),
    simple!("spi6", DID_SPI, 6, 0x68000, 0x130, 54),
    simple!("spi7", DID_SPI, 7, 0x6c000, 0x130, 55),
    simple!("spi8", DID_SPI, 8, 0x4c000, 0x130, 56),
    simple!("i2c0", DID_I2C, 0, 0x70000, 0x1000, 7),
    simple!("i2c1", DID_I2C, 1, 0x74000, 0x1000, 8),
    simple!("i2c2", DID_I2C, 2, 0x78000, 0x1000, 9),
    simple!("i2c3", DID_I2C, 3, 0x7c000, 0x1000, 10),
    simple!("i2c4", DID_I2C, 4, 0x80000, 0x1000, 11),
    simple!("i2c5", DID_I2C, 5, 0x84000, 0x1000, 12),
    simple!("i2c6", DID_I2C, 6, 0x88000, 0x1000, 13),
    simple!("pwm0", DID_PWM, 0, 0x98000, 0x100, 5),
    simple!("pwm1", DID_PWM, 1, 0x9c000, 0x100, 41),
    simple!("dma", DID_DMA, 0, 0x188000, 0x1000, 40),
    simple!("ethernet", DID_ETHERNET, 0, 0x100000, 0x4000, 6),
    // USBHOST*_0, the interrupt Linux uses (edge triggered).
    simple!("usb0", DID_USB, 0, 0x200000, 0x100000, 31),
    simple!("usb1", DID_USB, 1, 0x300000, 0x100000, 36),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// The size of BAR 1.
    const BAR1_SIZE: u64 = 0x40_0000;
    /// The number of RP1 interrupt sources (`RP1_INT_END`).
    const IRQ_COUNT: u32 = 61;

    #[test]
    fn regions_are_page_aligned_and_in_bar1() {
        let page_size = u64::from(zx::system_get_page_size());
        for peripheral in PERIPHERALS {
            assert!(!peripheral.regions.is_empty(), "{}", peripheral.name);
            for region in peripheral.regions {
                assert_eq!(region.offset % page_size, 0, "{} {}", peripheral.name, region.name);
                assert!(region.size > 0, "{} {}", peripheral.name, region.name);
                assert!(region.offset + region.size <= BAR1_SIZE, "{}", peripheral.name);
            }
        }
    }

    #[test]
    fn regions_do_not_overlap() {
        let mut regions: Vec<_> = PERIPHERALS.iter().flat_map(|p| p.regions).collect();
        regions.sort_by_key(|r| r.offset);
        for pair in regions.windows(2) {
            assert!(pair[0].offset + pair[0].size <= pair[1].offset, "{pair:?}");
        }
    }

    #[test]
    fn irqs_are_unique_and_valid() {
        let mut sources = HashSet::new();
        for irq in PERIPHERALS.iter().flat_map(|p| p.irqs) {
            assert!(irq.source < IRQ_COUNT, "{irq:?}");
            assert!(sources.insert(irq.source), "{irq:?}");
        }
    }

    #[test]
    fn names_and_instances_are_unique() {
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        for peripheral in PERIPHERALS {
            assert!(names.insert(peripheral.name), "{}", peripheral.name);
            assert!(ids.insert((peripheral.did, peripheral.instance)), "{}", peripheral.name);
        }
    }
}

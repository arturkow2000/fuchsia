// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Pin tables of the BCM2712 pin controllers, generated from the `pin_regs` and `pin_funcs` tables
//! of the Raspberry Pi Linux kernel's `drivers/pinctrl/bcm/pinctrl-bcm2712.c` (rpi-6.12.y).
//!
//! Pins are numbered as in Linux, which matches the GPIO controllers' `32 * bank + bit`: on the
//! always-on controller, `aon_gpio<n>` is pin `n` and `aon_sgpio<n>` is pin `32 + n`.

use crate::pinctrl::pin::{MuxField, PadField, PinDesc};

pub const C0: &[Option<PinDesc>] = &[
    // Pin 0.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 0 }),
        pad: Some(PadField { word: 7, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("vc_i2c0"),
            Some("gpclk0"),
            Some("enet0"),
            Some("vc_pwm1"),
            Some("vc_spi0"),
            Some("ir_in"),
            None,
        ],
    }),
    // Pin 1.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 1 }),
        pad: Some(PadField { word: 7, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("vc_i2c0"),
            Some("gpclk1"),
            Some("enet0"),
            Some("vc_pwm1"),
            Some("sr_edm_sense"),
            Some("vc_spi0"),
            Some("vc_uart3"),
        ],
    }),
    // Pin 2.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 2 }),
        pad: Some(PadField { word: 7, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("pdm"),
            Some("i2s_in"),
            Some("gpclk2"),
            Some("vc_spi4"),
            Some("pkt"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            None,
        ],
    }),
    // Pin 3.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 3 }),
        pad: Some(PadField { word: 7, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("pdm"),
            Some("i2s_in"),
            Some("vc_spi4"),
            Some("pkt"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            None,
            None,
        ],
    }),
    // Pin 4.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 4 }),
        pad: Some(PadField { word: 7, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("pdm"),
            Some("i2s_in"),
            Some("arm_jtag"),
            Some("vc_spi4"),
            Some("pkt"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            None,
        ],
    }),
    // Pin 5.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 5 }),
        pad: Some(PadField { word: 7, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("pdm"),
            Some("vc_i2c3"),
            Some("arm_jtag"),
            Some("sd_card_e"),
            Some("vc_spi4"),
            Some("pkt"),
            Some("vc_pcm"),
            Some("vc_i2c5"),
        ],
    }),
    // Pin 6.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 6 }),
        pad: Some(PadField { word: 7, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("pdm"),
            Some("vc_i2c3"),
            Some("arm_jtag"),
            Some("sd_card_e"),
            Some("vc_spi4"),
            Some("pkt"),
            Some("vc_pcm"),
            Some("vc_i2c5"),
        ],
    }),
    // Pin 7.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 7 }),
        pad: Some(PadField { word: 7, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("i2s_out"),
            Some("spdif_out"),
            Some("arm_jtag"),
            Some("sd_card_e"),
            Some("vc_i2c3"),
            Some("enet0_rgmii"),
            Some("vc_pcm"),
            Some("vc_spi4"),
        ],
    }),
    // Pin 8.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 0 }),
        pad: Some(PadField { word: 8, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("i2s_out"),
            Some("aud_fs_clk0"),
            Some("arm_jtag"),
            Some("sd_card_e"),
            Some("vc_i2c3"),
            Some("enet0_mii"),
            Some("vc_pcm"),
            Some("vc_spi4"),
        ],
    }),
    // Pin 9.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 1 }),
        pad: Some(PadField { word: 8, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("i2s_out"),
            Some("aud_fs_clk0"),
            Some("arm_jtag"),
            Some("sd_card_e"),
            Some("enet0_mii"),
            Some("sd_card_c"),
            Some("vc_spi4"),
            None,
        ],
    }),
    // Pin 10.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 2 }),
        pad: Some(PadField { word: 8, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("mtsif_alt1"),
            Some("i2s_in"),
            Some("i2s_out"),
            Some("vc_spi5"),
            Some("enet0_mii"),
            Some("sd_card_c"),
            Some("vc_spi4"),
        ],
    }),
    // Pin 11.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 3 }),
        pad: Some(PadField { word: 8, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("mtsif_alt1"),
            Some("i2s_in"),
            Some("i2s_out"),
            Some("vc_spi5"),
            Some("enet0_mii"),
            Some("sd_card_c"),
            Some("vc_spi4"),
        ],
    }),
    // Pin 12.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 4 }),
        pad: Some(PadField { word: 8, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("mtsif_alt1"),
            Some("i2s_in"),
            Some("i2s_out"),
            Some("vc_spi5"),
            Some("vc_i2csl"),
            Some("sd0"),
            Some("sd_card_d"),
        ],
    }),
    // Pin 13.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 5 }),
        pad: Some(PadField { word: 8, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("mtsif_alt1"),
            Some("i2s_out"),
            Some("usb_vbus"),
            Some("vc_spi5"),
            Some("vc_i2csl"),
            Some("sd0"),
            Some("sd_card_d"),
        ],
    }),
    // Pin 14.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 6 }),
        pad: Some(PadField { word: 8, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("vc_i2csl"),
            Some("enet0_rgmii"),
            Some("arm_jtag"),
            Some("vc_spi5"),
            Some("vc_pwm0"),
            Some("vc_i2c4"),
            Some("sd_card_d"),
        ],
    }),
    // Pin 15.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 7 }),
        pad: Some(PadField { word: 8, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("vc_i2csl"),
            Some("vc_spi3"),
            Some("arm_jtag"),
            Some("vc_pwm0"),
            Some("vc_i2c4"),
            Some("gpclk0"),
            None,
        ],
    }),
    // Pin 16.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 0 }),
        pad: Some(PadField { word: 8, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("i2s_out"),
            Some("vc_spi3"),
            Some("i2s_in"),
            Some("sd0"),
            Some("enet0_rgmii"),
            Some("gpclk1"),
            None,
        ],
    }),
    // Pin 17.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 1 }),
        pad: Some(PadField { word: 8, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("i2s_out"),
            Some("vc_spi3"),
            Some("i2s_in"),
            Some("ext_sc_clk"),
            Some("sd0"),
            Some("enet0_rgmii"),
            Some("gpclk2"),
        ],
    }),
    // Pin 18.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 2 }),
        pad: Some(PadField { word: 8, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("i2s_out"),
            Some("vc_spi3"),
            Some("i2s_in"),
            Some("sd0"),
            Some("enet0_rgmii"),
            Some("vc_pwm1"),
            None,
        ],
    }),
    // Pin 19.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 3 }),
        pad: Some(PadField { word: 8, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("usb_pwr"),
            Some("vc_spi3"),
            Some("pkt"),
            Some("spdif_out"),
            Some("sd0"),
            Some("ir_in"),
            Some("vc_pwm1"),
        ],
    }),
    // Pin 20.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 4 }),
        pad: Some(PadField { word: 8, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("uui"),
            Some("vc_uart0"),
            Some("arm_jtag"),
            Some("uart2"),
            Some("usb_pwr"),
            Some("vc_pcm"),
            Some("vc_uart4"),
        ],
    }),
    // Pin 21.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 5 }),
        pad: Some(PadField { word: 8, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("usb_pwr"),
            Some("uui"),
            Some("vc_uart0"),
            Some("arm_jtag"),
            Some("uart2"),
            Some("sd_card_b"),
            Some("vc_pcm"),
            Some("vc_uart4"),
        ],
    }),
    // Pin 22.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 6 }),
        pad: Some(PadField { word: 8, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("usb_pwr"),
            Some("enet0"),
            Some("vc_uart0"),
            Some("mtsif"),
            Some("uart2"),
            Some("usb_vbus"),
            Some("vc_pcm"),
            Some("vc_i2c5"),
        ],
    }),
    // Pin 23.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 7 }),
        pad: Some(PadField { word: 9, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("usb_vbus"),
            Some("enet0"),
            Some("vc_uart0"),
            Some("mtsif"),
            Some("uart2"),
            Some("i2s_out"),
            Some("vc_pcm"),
            Some("vc_i2c5"),
        ],
    }),
    // Pin 24.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 0 }),
        pad: Some(PadField { word: 9, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("uart0"),
            Some("enet0_rgmii"),
            Some("enet0_rgmii"),
            Some("vc_i2c4"),
            Some("vc_uart3"),
            None,
        ],
    }),
    // Pin 25.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 1 }),
        pad: Some(PadField { word: 9, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("uart0"),
            Some("enet0_rgmii"),
            Some("enet0_rgmii"),
            Some("vc_i2c4"),
            Some("vc_uart3"),
        ],
    }),
    // Pin 26.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 2 }),
        pad: Some(PadField { word: 9, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("uart0"),
            Some("enet0_rgmii"),
            Some("vc_uart4"),
            Some("vc_spi5"),
            None,
        ],
    }),
    // Pin 27.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 3 }),
        pad: Some(PadField { word: 9, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("uart0"),
            Some("enet0_rgmii"),
            Some("vc_uart4"),
            Some("vc_spi5"),
            None,
        ],
    }),
    // Pin 28.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 4 }),
        pad: Some(PadField { word: 9, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("enet0_rgmii"),
            Some("vc_uart4"),
            Some("vc_spi5"),
            None,
            None,
        ],
    }),
    // Pin 29.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 5 }),
        pad: Some(PadField { word: 9, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("enet0_rgmii"),
            Some("vc_uart4"),
            Some("vc_spi5"),
            None,
            None,
        ],
    }),
    // Pin 30.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 6 }),
        pad: Some(PadField { word: 9, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("gpclk0"),
            Some("vc_pwm0"),
            None,
        ],
    }),
    // Pin 31.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 7 }),
        pad: Some(PadField { word: 9, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("vc_spi3"),
            Some("vc_pwm0"),
            None,
        ],
    }),
    // Pin 32.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 0 }),
        pad: Some(PadField { word: 9, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sc0"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("vc_spi3"),
            Some("vc_uart3"),
            None,
        ],
    }),
    // Pin 33.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 1 }),
        pad: Some(PadField { word: 9, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("vc_spi3"),
            Some("vc_uart3"),
            None,
            None,
        ],
    }),
    // Pin 34.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 2 }),
        pad: Some(PadField { word: 9, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("ext_sc_clk"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("vc_spi3"),
            Some("vc_i2c5"),
            None,
        ],
    }),
    // Pin 35.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 3 }),
        pad: Some(PadField { word: 9, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("mtsif"),
            Some("pkt"),
            Some("sd2"),
            Some("enet0_rgmii"),
            Some("vc_spi3"),
            Some("vc_i2c5"),
            None,
            None,
        ],
    }),
    // Pin 36.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 4 }),
        pad: Some(PadField { word: 9, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif"),
            Some("sc0"),
            Some("i2s_in"),
            Some("vc_uart3"),
            Some("vc_uart2"),
            None,
            None,
        ],
    }),
    // Pin 37.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 5 }),
        pad: Some(PadField { word: 9, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif"),
            Some("sc0"),
            Some("vc_spi0"),
            Some("i2s_in"),
            Some("vc_uart3"),
            Some("vc_uart2"),
            None,
        ],
    }),
    // Pin 38.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 6 }),
        pad: Some(PadField { word: 10, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif_alt"),
            Some("sc0"),
            Some("vc_spi0"),
            Some("i2s_in"),
            Some("vc_uart3"),
            Some("vc_uart2"),
            None,
        ],
    }),
    // Pin 39.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 7 }),
        pad: Some(PadField { word: 10, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif_alt"),
            Some("sc0"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            Some("vc_uart2"),
            None,
            None,
        ],
    }),
    // Pin 40.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 0 }),
        pad: Some(PadField { word: 10, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif_alt"),
            Some("sc0"),
            Some("vc_spi0"),
            Some("bsc_m3"),
            None,
            None,
            None,
        ],
    }),
    // Pin 41.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 1 }),
        pad: Some(PadField { word: 10, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("sd0"),
            Some("mtsif_alt"),
            Some("sc0"),
            Some("vc_spi0"),
            Some("bsc_m3"),
            None,
            None,
            None,
        ],
    }),
    // Pin 42.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 2 }),
        pad: Some(PadField { word: 10, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("vc_spi0"),
            Some("mtsif_alt"),
            Some("vc_i2c0"),
            Some("sd_card_a"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            Some("pdm"),
            Some("spi_m"),
        ],
    }),
    // Pin 43.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 3 }),
        pad: Some(PadField { word: 10, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("vc_spi0"),
            Some("mtsif_alt"),
            Some("vc_i2c0"),
            Some("sd_card_a"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            Some("pdm"),
            Some("spi_m"),
        ],
    }),
    // Pin 44.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 4 }),
        pad: Some(PadField { word: 10, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("vc_spi0"),
            Some("mtsif_alt"),
            Some("enet0"),
            Some("sd_card_a"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            Some("pdm"),
            Some("spi_m"),
        ],
    }),
    // Pin 45.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 5 }),
        pad: Some(PadField { word: 10, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("vc_spi0"),
            Some("mtsif_alt"),
            Some("enet0"),
            Some("sd_card_a"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            Some("pdm"),
            Some("spi_m"),
        ],
    }),
    // Pin 46.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 6 }),
        pad: Some(PadField { word: 10, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("vc_spi0"),
            Some("mtsif_alt"),
            Some("sd_card_a"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            Some("pdm"),
            Some("spi_m"),
            None,
        ],
    }),
    // Pin 47.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 7 }),
        pad: Some(PadField { word: 10, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("enet0"),
            Some("mtsif_alt"),
            Some("i2s_out"),
            Some("mtsif_alt1"),
            Some("arm_jtag"),
            None,
            None,
            None,
        ],
    }),
    // Pin 48.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 0 }),
        pad: Some(PadField { word: 10, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("sc0"),
            Some("usb_pwr"),
            Some("spdif_out"),
            Some("mtsif"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 49.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 1 }),
        pad: Some(PadField { word: 10, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("sc0"),
            Some("usb_pwr"),
            Some("aud_fs_clk0"),
            Some("mtsif"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 50.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 2 }),
        pad: Some(PadField { word: 10, slot: 12 }),
        primary_function: "gpio",
        functions: [Some("sc0"), Some("usb_vbus"), Some("sc0"), None, None, None, None, None],
    }),
    // Pin 51.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 3 }),
        pad: Some(PadField { word: 10, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("sc0"),
            Some("enet0"),
            Some("sc0"),
            Some("sr_edm_sense"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 52.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 4 }),
        pad: Some(PadField { word: 10, slot: 14 }),
        primary_function: "gpio",
        functions: [Some("sc0"), Some("enet0"), Some("vc_pwm1"), None, None, None, None, None],
    }),
    // Pin 53.
    Some(PinDesc {
        mux: Some(MuxField { word: 6, slot: 5 }),
        pad: Some(PadField { word: 11, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("sc0"),
            Some("enet0_rgmii"),
            Some("ext_sc_clk"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 54.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 1 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 55.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 2 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 56.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 3 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 57.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 4 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 58.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 5 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 59.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 6 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 60.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 7 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 61.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 8 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 62.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 9 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 63.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 10 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 64.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 11, slot: 11 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
];

pub const C0_AON: &[Option<PinDesc>] = &[
    // Pin 0.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 0 }),
        pad: Some(PadField { word: 6, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("ir_in"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            Some("vc_i2c3"),
            Some("te0"),
            Some("vc_i2c0"),
            None,
            None,
        ],
    }),
    // Pin 1.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 1 }),
        pad: Some(PadField { word: 6, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("vc_pwm0"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            Some("vc_i2c3"),
            Some("te1"),
            Some("aon_pwm"),
            Some("vc_i2c0"),
            Some("vc_pwm1"),
        ],
    }),
    // Pin 2.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 2 }),
        pad: Some(PadField { word: 6, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("vc_pwm0"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            Some("ctl_hdmi_5v"),
            Some("fl0"),
            Some("aon_pwm"),
            Some("ir_in"),
            Some("vc_pwm1"),
        ],
    }),
    // Pin 3.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 3 }),
        pad: Some(PadField { word: 6, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("ir_in"),
            Some("vc_spi0"),
            Some("vc_uart3"),
            Some("aon_fp_4sec_resetb"),
            Some("fl1"),
            Some("sd_card_g"),
            Some("aon_gpclk"),
            None,
        ],
    }),
    // Pin 4.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 4 }),
        pad: Some(PadField { word: 6, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("gpclk0"),
            Some("vc_spi0"),
            Some("vc_i2csl"),
            Some("aon_gpclk"),
            Some("pm_led_out"),
            Some("aon_pwm"),
            Some("sd_card_g"),
            Some("vc_pwm0"),
        ],
    }),
    // Pin 5.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 5 }),
        pad: Some(PadField { word: 7, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("gpclk1"),
            Some("ir_in"),
            Some("vc_i2csl"),
            Some("clk_observe"),
            Some("aon_pwm"),
            Some("sd_card_g"),
            Some("vc_pwm0"),
            None,
        ],
    }),
    // Pin 6.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 6 }),
        pad: Some(PadField { word: 7, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart4"),
            Some("gpclk2"),
            Some("ctl_hdmi_5v"),
            Some("vc_uart0"),
            Some("vc_spi3"),
            None,
            None,
        ],
    }),
    // Pin 7.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 7 }),
        pad: Some(PadField { word: 7, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart4"),
            Some("gpclk0"),
            Some("aon_pwm"),
            Some("vc_uart0"),
            Some("vc_spi3"),
            None,
            None,
        ],
    }),
    // Pin 8.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 0 }),
        pad: Some(PadField { word: 7, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart4"),
            Some("vc_i2csl"),
            Some("ctl_hdmi_5v"),
            Some("vc_uart0"),
            Some("vc_spi3"),
            None,
            None,
        ],
    }),
    // Pin 9.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 1 }),
        pad: Some(PadField { word: 7, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart4"),
            Some("vc_i2csl"),
            Some("aon_pwm"),
            Some("vc_uart0"),
            Some("vc_spi3"),
            None,
            None,
        ],
    }),
    // Pin 10.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 2 }),
        pad: Some(PadField { word: 7, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("tsio"),
            Some("ctl_hdmi_5v"),
            Some("sc0"),
            Some("spdif_out"),
            Some("vc_spi5"),
            Some("usb_pwr"),
            Some("aon_gpclk"),
            Some("sd_card_f"),
        ],
    }),
    // Pin 11.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 3 }),
        pad: Some(PadField { word: 7, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("tsio"),
            Some("uart0"),
            Some("sc0"),
            Some("aud_fs_clk0"),
            Some("vc_spi5"),
            Some("usb_vbus"),
            Some("vc_uart2"),
            Some("sd_card_f"),
        ],
    }),
    // Pin 12.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 4 }),
        pad: Some(PadField { word: 7, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("tsio"),
            Some("uart0"),
            Some("vc_uart0"),
            Some("tsio"),
            Some("vc_spi5"),
            Some("usb_pwr"),
            Some("vc_uart2"),
            Some("sd_card_f"),
        ],
    }),
    // Pin 13.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 5 }),
        pad: Some(PadField { word: 7, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m1"),
            Some("uart0"),
            Some("vc_uart0"),
            Some("uui"),
            Some("vc_spi5"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            Some("vc_i2c3"),
        ],
    }),
    // Pin 14.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 6 }),
        pad: Some(PadField { word: 7, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m1"),
            Some("uart0"),
            Some("vc_uart0"),
            Some("uui"),
            Some("vc_spi5"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            Some("vc_i2c3"),
        ],
    }),
    // Pin 15.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 7 }),
        pad: Some(PadField { word: 7, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("ir_in"),
            Some("aon_fp_4sec_resetb"),
            Some("vc_uart0"),
            Some("pm_led_out"),
            Some("ctl_hdmi_5v"),
            Some("aon_pwm"),
            Some("aon_gpclk"),
            None,
        ],
    }),
    // Pin 16.
    Some(PinDesc {
        mux: Some(MuxField { word: 5, slot: 0 }),
        pad: Some(PadField { word: 7, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("aon_cpu_standbyb"),
            Some("gpclk0"),
            Some("pm_led_out"),
            Some("ctl_hdmi_5v"),
            Some("vc_pwm0"),
            Some("usb_pwr"),
            Some("aud_fs_clk0"),
            None,
        ],
    }),
    None, // Pin 17.
    None, // Pin 18.
    None, // Pin 19.
    None, // Pin 20.
    None, // Pin 21.
    None, // Pin 22.
    None, // Pin 23.
    None, // Pin 24.
    None, // Pin 25.
    None, // Pin 26.
    None, // Pin 27.
    None, // Pin 28.
    None, // Pin 29.
    None, // Pin 30.
    None, // Pin 31.
    // Pin 32.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx0_bsc"),
            Some("hdmi_tx0_auto_i2c"),
            Some("bsc_m0"),
            Some("vc_i2c0"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 33.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 1 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx0_bsc"),
            Some("hdmi_tx0_auto_i2c"),
            Some("bsc_m0"),
            Some("vc_i2c0"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 34.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 2 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx1_bsc"),
            Some("hdmi_tx1_auto_i2c"),
            Some("bsc_m1"),
            Some("vc_i2c4"),
            Some("ctl_hdmi_5v"),
            None,
            None,
            None,
        ],
    }),
    // Pin 35.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 3 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx1_bsc"),
            Some("hdmi_tx1_auto_i2c"),
            Some("bsc_m1"),
            Some("vc_i2c4"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 36.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("avs_pmu_bsc"),
            Some("bsc_m2"),
            Some("vc_i2c5"),
            Some("ctl_hdmi_5v"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 37.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("avs_pmu_bsc"),
            Some("bsc_m2"),
            Some("vc_i2c5"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
];

pub const D0: &[Option<PinDesc>] = &[
    None, // Pin 0.
    // Pin 1.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 0 }),
        pad: Some(PadField { word: 4, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c0"),
            Some("usb_pwr"),
            Some("gpclk0"),
            Some("sd_card_e"),
            Some("vc_spi3"),
            Some("sr_edm_sense"),
            Some("vc_spi0"),
            Some("vc_uart0"),
        ],
    }),
    // Pin 2.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 1 }),
        pad: Some(PadField { word: 4, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c0"),
            Some("usb_pwr"),
            Some("gpclk1"),
            Some("sd_card_e"),
            Some("vc_spi3"),
            Some("clk_observe"),
            Some("vc_spi0"),
            Some("vc_uart0"),
        ],
    }),
    // Pin 3.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 2 }),
        pad: Some(PadField { word: 4, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c3"),
            Some("usb_vbus"),
            Some("gpclk2"),
            Some("sd_card_e"),
            Some("vc_spi3"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            None,
        ],
    }),
    // Pin 4.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 3 }),
        pad: Some(PadField { word: 4, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c3"),
            Some("vc_pwm1"),
            Some("vc_spi3"),
            Some("sd_card_e"),
            Some("vc_spi3"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            None,
        ],
    }),
    None, // Pin 5.
    None, // Pin 6.
    None, // Pin 7.
    None, // Pin 8.
    None, // Pin 9.
    // Pin 10.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 4 }),
        pad: Some(PadField { word: 4, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("vc_pwm1"),
            Some("vc_spi3"),
            Some("sd_card_e"),
            Some("vc_spi3"),
            Some("gpclk0"),
            None,
            None,
        ],
    }),
    // Pin 11.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 5 }),
        pad: Some(PadField { word: 4, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m3"),
            Some("vc_spi3"),
            Some("clk_observe"),
            Some("sd_card_c"),
            Some("gpclk1"),
            None,
            None,
            None,
        ],
    }),
    // Pin 12.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 6 }),
        pad: Some(PadField { word: 4, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("vc_spi3"),
            Some("sd_card_c"),
            Some("sd_card_d"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 13.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 7 }),
        pad: Some(PadField { word: 4, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("vc_spi3"),
            Some("sd_card_c"),
            Some("sd_card_d"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 14.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 0 }),
        pad: Some(PadField { word: 4, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("uui"),
            Some("arm_jtag"),
            Some("vc_pwm0"),
            Some("vc_i2c0"),
            Some("sd_card_d"),
            None,
            None,
        ],
    }),
    // Pin 15.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 1 }),
        pad: Some(PadField { word: 4, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("spi_s"),
            Some("uui"),
            Some("arm_jtag"),
            Some("vc_pwm0"),
            Some("vc_i2c0"),
            Some("gpclk0"),
            None,
            None,
        ],
    }),
    None, // Pin 16.
    None, // Pin 17.
    // Pin 18.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 2 }),
        pad: Some(PadField { word: 5, slot: 0 }),
        primary_function: "gpio",
        functions: [Some("sd_card_f"), Some("vc_pwm1"), None, None, None, None, None, None],
    }),
    // Pin 19.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 3 }),
        pad: Some(PadField { word: 5, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_f"),
            Some("usb_pwr"),
            Some("vc_pwm1"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 20.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 4 }),
        pad: Some(PadField { word: 5, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c3"),
            Some("uui"),
            Some("vc_uart0"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            None,
            None,
            None,
        ],
    }),
    // Pin 21.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 5 }),
        pad: Some(PadField { word: 5, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("vc_i2c3"),
            Some("uui"),
            Some("vc_uart0"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            None,
            None,
            None,
        ],
    }),
    // Pin 22.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 6 }),
        pad: Some(PadField { word: 5, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_f"),
            Some("vc_uart0"),
            Some("vc_i2c3"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 23.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 7 }),
        pad: Some(PadField { word: 5, slot: 5 }),
        primary_function: "gpio",
        functions: [Some("vc_uart0"), Some("vc_i2c3"), None, None, None, None, None, None],
    }),
    // Pin 24.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 0 }),
        pad: Some(PadField { word: 5, slot: 6 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("uart0"),
            Some("usb_pwr"),
            Some("vc_uart2"),
            Some("vc_uart0"),
            None,
        ],
    }),
    // Pin 25.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 1 }),
        pad: Some(PadField { word: 5, slot: 7 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("uart0"),
            Some("usb_pwr"),
            Some("vc_uart2"),
            Some("vc_uart0"),
            None,
        ],
    }),
    // Pin 26.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 2 }),
        pad: Some(PadField { word: 5, slot: 8 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("uart0"),
            Some("usb_vbus"),
            Some("vc_uart2"),
            Some("vc_spi0"),
            None,
        ],
    }),
    // Pin 27.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 3 }),
        pad: Some(PadField { word: 5, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("uart0"),
            Some("vc_uart2"),
            Some("vc_spi0"),
            None,
            None,
        ],
    }),
    // Pin 28.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 4 }),
        pad: Some(PadField { word: 5, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("sd_card_b"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("vc_i2c0"),
            Some("vc_spi0"),
            None,
            None,
            None,
        ],
    }),
    // Pin 29.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 5 }),
        pad: Some(PadField { word: 5, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("arm_jtag"),
            Some("vc_i2c0"),
            Some("vc_spi0"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 30.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 6 }),
        pad: Some(PadField { word: 5, slot: 12 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("gpclk0"), Some("vc_pwm0"), None, None, None, None, None],
    }),
    // Pin 31.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 7 }),
        pad: Some(PadField { word: 5, slot: 13 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("vc_spi3"), Some("vc_pwm0"), None, None, None, None, None],
    }),
    // Pin 32.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 0 }),
        pad: Some(PadField { word: 5, slot: 14 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("vc_spi3"), Some("vc_uart3"), None, None, None, None, None],
    }),
    // Pin 33.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 1 }),
        pad: Some(PadField { word: 6, slot: 0 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("vc_spi3"), Some("vc_uart3"), None, None, None, None, None],
    }),
    // Pin 34.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 2 }),
        pad: Some(PadField { word: 6, slot: 1 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("vc_spi3"), Some("vc_i2c5"), None, None, None, None, None],
    }),
    // Pin 35.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 3 }),
        pad: Some(PadField { word: 6, slot: 2 }),
        primary_function: "gpio",
        functions: [Some("sd2"), Some("vc_spi3"), Some("vc_i2c5"), None, None, None, None, None],
    }),
    // Pin 36.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 3 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 37.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 4 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 38.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 5 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 39.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 6 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 40.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 7 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 41.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 8 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 42.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 9 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 43.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 10 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 44.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 11 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 45.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 12 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
    // Pin 46.
    Some(PinDesc {
        mux: None,
        pad: Some(PadField { word: 6, slot: 13 }),
        primary_function: "emmc",
        functions: [None, None, None, None, None, None, None, None],
    }),
];

pub const D0_AON: &[Option<PinDesc>] = &[
    // Pin 0.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 0 }),
        pad: Some(PadField { word: 5, slot: 9 }),
        primary_function: "gpio",
        functions: [
            Some("ir_in"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            Some("vc_i2c3"),
            Some("uart0"),
            Some("vc_i2c0"),
            None,
            None,
        ],
    }),
    // Pin 1.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 1 }),
        pad: Some(PadField { word: 5, slot: 10 }),
        primary_function: "gpio",
        functions: [
            Some("vc_pwm0"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            Some("vc_i2c3"),
            Some("uart0"),
            Some("aon_pwm"),
            Some("vc_i2c0"),
            Some("vc_pwm1"),
        ],
    }),
    // Pin 2.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 2 }),
        pad: Some(PadField { word: 5, slot: 11 }),
        primary_function: "gpio",
        functions: [
            Some("vc_pwm0"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            Some("ctl_hdmi_5v"),
            Some("uart0"),
            Some("aon_pwm"),
            Some("ir_in"),
            Some("vc_pwm1"),
        ],
    }),
    // Pin 3.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 3 }),
        pad: Some(PadField { word: 5, slot: 12 }),
        primary_function: "gpio",
        functions: [
            Some("ir_in"),
            Some("vc_spi0"),
            Some("vc_uart0"),
            Some("uart0"),
            Some("sd_card_g"),
            Some("aon_gpclk"),
            None,
            None,
        ],
    }),
    // Pin 4.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 4 }),
        pad: Some(PadField { word: 5, slot: 13 }),
        primary_function: "gpio",
        functions: [
            Some("gpclk0"),
            Some("vc_spi0"),
            Some("pm_led_out"),
            Some("aon_pwm"),
            Some("sd_card_g"),
            Some("vc_pwm0"),
            None,
            None,
        ],
    }),
    // Pin 5.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 5 }),
        pad: Some(PadField { word: 5, slot: 14 }),
        primary_function: "gpio",
        functions: [
            Some("gpclk1"),
            Some("ir_in"),
            Some("aon_pwm"),
            Some("sd_card_g"),
            Some("vc_pwm0"),
            None,
            None,
            None,
        ],
    }),
    // Pin 6.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 6 }),
        pad: Some(PadField { word: 6, slot: 0 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart2"),
            Some("ctl_hdmi_5v"),
            Some("gpclk2"),
            Some("vc_spi3"),
            None,
            None,
            None,
        ],
    }),
    None, // Pin 7.
    // Pin 8.
    Some(PinDesc {
        mux: Some(MuxField { word: 3, slot: 7 }),
        pad: Some(PadField { word: 6, slot: 1 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart2"),
            Some("ctl_hdmi_5v"),
            Some("vc_spi0"),
            Some("vc_spi3"),
            None,
            None,
            None,
        ],
    }),
    // Pin 9.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 0 }),
        pad: Some(PadField { word: 6, slot: 2 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart2"),
            Some("vc_uart0"),
            Some("aon_pwm"),
            Some("vc_spi0"),
            Some("vc_uart2"),
            Some("vc_spi3"),
            None,
        ],
    }),
    None, // Pin 10.
    None, // Pin 11.
    // Pin 12.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 1 }),
        pad: Some(PadField { word: 6, slot: 3 }),
        primary_function: "gpio",
        functions: [
            Some("uart1"),
            Some("vc_uart2"),
            Some("vc_uart0"),
            Some("vc_spi0"),
            Some("usb_pwr"),
            Some("vc_uart2"),
            Some("vc_spi3"),
            None,
        ],
    }),
    // Pin 13.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 2 }),
        pad: Some(PadField { word: 6, slot: 4 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m1"),
            Some("vc_uart0"),
            Some("uui"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            Some("vc_i2c3"),
            None,
        ],
    }),
    // Pin 14.
    Some(PinDesc {
        mux: Some(MuxField { word: 4, slot: 3 }),
        pad: Some(PadField { word: 6, slot: 5 }),
        primary_function: "gpio",
        functions: [
            Some("bsc_m1"),
            Some("aon_gpclk"),
            Some("vc_uart0"),
            Some("uui"),
            Some("vc_spi0"),
            Some("arm_jtag"),
            Some("vc_uart2"),
            Some("vc_i2c3"),
        ],
    }),
    None, // Pin 15.
    None, // Pin 16.
    None, // Pin 17.
    None, // Pin 18.
    None, // Pin 19.
    None, // Pin 20.
    None, // Pin 21.
    None, // Pin 22.
    None, // Pin 23.
    None, // Pin 24.
    None, // Pin 25.
    None, // Pin 26.
    None, // Pin 27.
    None, // Pin 28.
    None, // Pin 29.
    None, // Pin 30.
    None, // Pin 31.
    // Pin 32.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx0_bsc"),
            Some("hdmi_tx0_auto_i2c"),
            Some("bsc_m0"),
            Some("vc_i2c0"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 33.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 1 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx0_bsc"),
            Some("hdmi_tx0_auto_i2c"),
            Some("bsc_m0"),
            Some("vc_i2c0"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 34.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 2 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx1_bsc"),
            Some("hdmi_tx1_auto_i2c"),
            Some("bsc_m1"),
            Some("vc_i2c0"),
            Some("ctl_hdmi_5v"),
            None,
            None,
            None,
        ],
    }),
    // Pin 35.
    Some(PinDesc {
        mux: Some(MuxField { word: 0, slot: 3 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("hdmi_tx1_bsc"),
            Some("hdmi_tx1_auto_i2c"),
            Some("bsc_m1"),
            Some("vc_i2c0"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 36.
    Some(PinDesc {
        mux: Some(MuxField { word: 1, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("avs_pmu_bsc"),
            Some("bsc_m2"),
            Some("vc_i2c3"),
            Some("ctl_hdmi_5v"),
            None,
            None,
            None,
            None,
        ],
    }),
    // Pin 37.
    Some(PinDesc {
        mux: Some(MuxField { word: 2, slot: 0 }),
        pad: None,
        primary_function: "gpio",
        functions: [
            Some("avs_pmu_bsc"),
            Some("bsc_m2"),
            Some("vc_i2c3"),
            None,
            None,
            None,
            None,
            None,
        ],
    }),
];

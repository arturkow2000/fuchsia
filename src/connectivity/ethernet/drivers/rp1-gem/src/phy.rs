// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The BCM54213PE PHY, as Linux's `drivers/net/phy/broadcom.c` and the generic PHY code in
//! `phy_device.c` drive it: autonegotiation, and polling for the link each second (`PHY_POLL`).

use bitfield::bitfield;
use log::info;
use mmio::Mmio;
use zx::Status;

use crate::mdio;
use crate::registers::GemRegs;

/// The MDIO address of the BCM54213PE (`ethernet-phy@1` in the devicetree).
pub const PHY_ADDR: u8 = 1;

/// How often to poll for the link (`PHY_STATE_TIME`).
pub const POLL_INTERVAL: zx::MonotonicDuration = zx::MonotonicDuration::from_seconds(1);

/// Clause 22 registers (`include/uapi/linux/mii.h`).
const MII_BMCR: u8 = 0x00;
const MII_BMSR: u8 = 0x01;
const MII_ADVERTISE: u8 = 0x04;
const MII_LPA: u8 = 0x05;
const MII_CTRL1000: u8 = 0x09;
const MII_STAT1000: u8 = 0x0a;
/// Broadcom's auxiliary control (`MII_BCM54XX_AUX_CTL`) and shadow (`MII_BCM54XX_SHD`) registers.
const MII_BCM54XX_AUX_CTL: u8 = 0x18;
const MII_BCM54XX_SHD: u8 = 0x1c;

/// The miscellaneous control shadow of `AUX_CTL` (`MII_BCM54XX_AUXCTL_SHDWSEL_MISC`).
const AUXCTL_SHDWSEL_MISC: u8 = 0x7;
/// The clock control shadow of `0x1c` (`BCM54810_SHD_CLK_CTL`).
const SHD_CLK_CTL: u8 = 0x3;

bitfield! {
    /// Basic mode control (`MII_BMCR`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Bmcr(u16);
    impl Debug;
    /// Restart autonegotiation (`BMCR_ANRESTART`).
    bool, _, set_anrestart: 9;
    /// Isolate the PHY from the MII (`BMCR_ISOLATE`).
    bool, _, set_isolate: 10;
    /// Power down (`BMCR_PDOWN`).
    bool, _, set_pdown: 11;
    /// Enable autonegotiation (`BMCR_ANENABLE`).
    bool, _, set_anenable: 12;
}

bitfield! {
    /// Basic mode status (`MII_BMSR`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Bmsr(u16);
    impl Debug;
    /// The link is up; latched low (`BMSR_LSTATUS`).
    bool, lstatus, _: 2;
    /// Autonegotiation is done (`BMSR_ANEGCOMPLETE`).
    bool, anegcomplete, _: 5;
}

bitfield! {
    /// What the PHY advertises (`MII_ADVERTISE`), or its link partner did (`MII_LPA`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Advertise(u16);
    impl Debug;
    /// The selector: 1 for IEEE 802.3 (`ADVERTISE_CSMA`).
    u8, _, set_selector: 4, 0;
    bool, half_10, set_half_10: 5;
    bool, full_10, set_full_10: 6;
    bool, half_100, set_half_100: 7;
    bool, full_100, set_full_100: 8;
    /// Symmetric pause (`ADVERTISE_PAUSE_CAP`).
    bool, pause, set_pause: 10;
    /// Asymmetric pause (`ADVERTISE_PAUSE_ASYM`).
    bool, asym_pause, set_asym_pause: 11;
}

bitfield! {
    /// 1000BASE-T control (`MII_CTRL1000`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Ctrl1000(u16);
    impl Debug;
    bool, half_1000, set_half_1000: 8;
    bool, full_1000, set_full_1000: 9;
}

bitfield! {
    /// 1000BASE-T status (`MII_STAT1000`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Stat1000(u16);
    impl Debug;
    /// The link partner can do 1000BASE-T half duplex (`LPA_1000HALF`).
    bool, half_1000, _: 10;
    /// The link partner can do 1000BASE-T full duplex (`LPA_1000FULL`).
    bool, full_1000, _: 11;
}

bitfield! {
    /// The miscellaneous control shadow of `AUX_CTL`.
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct AuxctlMisc(u16);
    impl Debug;
    /// Which shadow to write (`MII_BCM54XX_AUXCTL_SHDWSEL_MASK`).
    u8, _, set_shadow: 2, 0;
    /// Delay RXC for RXD, for RGMII-ID (`MII_BCM54XX_AUXCTL_SHDWSEL_MISC_RGMII_SKEW_EN`).
    bool, _, set_rgmii_skew_en: 8;
    /// Which shadow to read (`MII_BCM54XX_AUXCTL_SHDWSEL_READ_SHIFT`).
    u8, _, set_read_shadow: 14, 12;
    /// Enable writing the shadow (`MII_BCM54XX_AUXCTL_MISC_WREN`).
    bool, _, set_wren: 15;
}

bitfield! {
    /// A shadow of register `0x1c`.
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct Shadow(u16);
    impl Debug;
    /// The data (`MII_BCM54XX_SHD_DATA`).
    u16, data, set_data: 9, 0;
    /// Which shadow (`MII_BCM54XX_SHD_VAL`).
    u8, _, set_shadow: 14, 10;
    /// Write the shadow (`MII_BCM54XX_SHD_WRITE`).
    bool, _, set_write: 15;
}

bitfield! {
    /// The clock control shadow of register `0x1c`.
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    struct ShdClkCtl(u16);
    impl Debug;
    /// Delay GTXCLK for TXD, for RGMII-ID (`BCM54810_SHD_CLK_CTL_GTXCLK_EN`).
    bool, _, set_gtxclk_en: 9;
}

/// The speed of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Mbps10,
    Mbps100,
    Mbps1000,
}

/// A link the PHY negotiated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub speed: Speed,
    pub full_duplex: bool,
    /// The MAC should honour pause frames from the link partner.
    pub rx_pause: bool,
}

async fn read<M: Mmio>(regs: &mut GemRegs<M>, reg: u8) -> Result<u16, Status> {
    mdio::read(regs, PHY_ADDR, reg).await
}

async fn write<M: Mmio>(regs: &mut GemRegs<M>, reg: u8, value: u16) -> Result<(), Status> {
    mdio::write(regs, PHY_ADDR, reg, value).await
}

/// Sets up the PHY for RGMII with internal delays both ways (`phy-mode = "rgmii-id"`), as
/// `bcm54213pe_config_init` does, and starts autonegotiation (`genphy_config_aneg`).
///
/// TODO: Linux also sets up the LEDs and the PHY's interrupts, which aren't wired on the Pi 5.
pub async fn init<M: Mmio>(regs: &mut GemRegs<M>) -> Result<(), Status> {
    // `bcm54xx_config_clock_delay`: RXC skew in the miscellaneous control shadow of AUX_CTL...
    let mut select = AuxctlMisc::default();
    select.set_shadow(AUXCTL_SHDWSEL_MISC);
    select.set_read_shadow(AUXCTL_SHDWSEL_MISC);
    write(regs, MII_BCM54XX_AUX_CTL, select.0).await?;
    let mut misc = AuxctlMisc(read(regs, MII_BCM54XX_AUX_CTL).await?);
    misc.set_wren(true);
    misc.set_rgmii_skew_en(true);
    // `bcm54xx_auxctl_write` ORs in the shadow.
    misc.set_shadow(AUXCTL_SHDWSEL_MISC);
    write(regs, MII_BCM54XX_AUX_CTL, misc.0).await?;

    // ...and the GTXCLK delay in the clock control shadow of 0x1c.
    let mut select = Shadow::default();
    select.set_shadow(SHD_CLK_CTL);
    write(regs, MII_BCM54XX_SHD, select.0).await?;
    let mut clk_ctl = ShdClkCtl(Shadow(read(regs, MII_BCM54XX_SHD).await?).data());
    clk_ctl.set_gtxclk_en(true);
    let mut shadow = Shadow::default();
    shadow.set_write(true);
    shadow.set_shadow(SHD_CLK_CTL);
    shadow.set_data(clk_ctl.0);
    write(regs, MII_BCM54XX_SHD, shadow.0).await?;

    // `genphy_config_advert`: what the GEM can do (`macb_phylink_get_caps`): 10 and 100 Mbit/s,
    // 1000 Mbit/s full duplex only, and both kinds of pause.
    let mut advertise = Advertise::default();
    advertise.set_selector(1);
    advertise.set_half_10(true);
    advertise.set_full_10(true);
    advertise.set_half_100(true);
    advertise.set_full_100(true);
    advertise.set_pause(true);
    advertise.set_asym_pause(true);
    write(regs, MII_ADVERTISE, advertise.0).await?;
    let mut ctrl1000 = Ctrl1000(read(regs, MII_CTRL1000).await?);
    ctrl1000.set_half_1000(false);
    ctrl1000.set_full_1000(true);
    write(regs, MII_CTRL1000, ctrl1000.0).await?;

    // `genphy_resume` and `genphy_restart_aneg`.
    let mut bmcr = Bmcr(read(regs, MII_BMCR).await?);
    bmcr.set_pdown(false);
    bmcr.set_isolate(false);
    bmcr.set_anenable(true);
    bmcr.set_anrestart(true);
    write(regs, MII_BMCR, bmcr.0).await
}

/// The link now, given that it was `was_up` (`genphy_read_status`).
pub async fn poll<M: Mmio>(regs: &mut GemRegs<M>, was_up: bool) -> Result<Option<Link>, Status> {
    // The link status is latched low: read it again to get the current state, unless the link was
    // up, so that a short drop is seen (`genphy_update_link`).
    let mut bmsr = Bmsr(read(regs, MII_BMSR).await?);
    if !was_up && !bmsr.lstatus() {
        bmsr = Bmsr(read(regs, MII_BMSR).await?);
    }
    if !bmsr.lstatus() || !bmsr.anegcomplete() {
        return Ok(None);
    }
    let advertise = Advertise(read(regs, MII_ADVERTISE).await?);
    let lpa = Advertise(read(regs, MII_LPA).await?);
    let ctrl1000 = Ctrl1000(read(regs, MII_CTRL1000).await?);
    let stat1000 = Stat1000(read(regs, MII_STAT1000).await?);
    let link = resolve(advertise, lpa, ctrl1000, stat1000);
    if link.is_none() {
        info!("PHY {PHY_ADDR}: the link is up but there's no common mode");
    }
    Ok(link)
}

/// The best mode both ends advertise (`phy_resolve_aneg_linkmode`), and whether to honour pause
/// frames (`linkmode_resolve_pause`).
fn resolve(
    advertise: Advertise,
    lpa: Advertise,
    ctrl1000: Ctrl1000,
    stat1000: Stat1000,
) -> Option<Link> {
    let (speed, full_duplex) = if ctrl1000.full_1000() && stat1000.full_1000() {
        (Speed::Mbps1000, true)
    } else if ctrl1000.half_1000() && stat1000.half_1000() {
        (Speed::Mbps1000, false)
    } else if advertise.full_100() && lpa.full_100() {
        (Speed::Mbps100, true)
    } else if advertise.half_100() && lpa.half_100() {
        (Speed::Mbps100, false)
    } else if advertise.full_10() && lpa.full_10() {
        (Speed::Mbps10, true)
    } else if advertise.half_10() && lpa.half_10() {
        (Speed::Mbps10, false)
    } else {
        return None;
    };
    let rx_pause = full_duplex
        && ((advertise.pause() && lpa.pause())
            || (advertise.asym_pause() && lpa.asym_pause() && advertise.pause()));
    Some(Link { speed, full_duplex, rx_pause })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ours() -> (Advertise, Ctrl1000) {
        // ADVERTISE_CSMA | ADVERTISE_ALL | ADVERTISE_PAUSE_CAP | ADVERTISE_PAUSE_ASYM, and
        // ADVERTISE_1000FULL.
        (Advertise(0x0de1), Ctrl1000(0x0200))
    }

    #[fuchsia::test]
    fn gigabit() {
        let (advertise, ctrl1000) = ours();
        // LPA_1000FULL and LPA_1000HALF, and a partner with symmetric pause.
        let link = resolve(advertise, Advertise(0x05e1), ctrl1000, Stat1000(0x0c00)).unwrap();
        assert_eq!(link, Link { speed: Speed::Mbps1000, full_duplex: true, rx_pause: true });
    }

    #[fuchsia::test]
    fn fast_ethernet_half_duplex() {
        let (advertise, ctrl1000) = ours();
        // LPA_10HALF | LPA_100HALF, no pause, and no 1000BASE-T.
        let link = resolve(advertise, Advertise(0x00a1), ctrl1000, Stat1000(0)).unwrap();
        assert_eq!(link, Link { speed: Speed::Mbps100, full_duplex: false, rx_pause: false });
    }

    #[fuchsia::test]
    fn asymmetric_pause() {
        let (advertise, ctrl1000) = ours();
        // LPA_100FULL | LPA_PAUSE_ASYM.
        let link = resolve(advertise, Advertise(0x0901), ctrl1000, Stat1000(0)).unwrap();
        assert_eq!(link, Link { speed: Speed::Mbps100, full_duplex: true, rx_pause: true });
    }

    #[fuchsia::test]
    fn no_common_mode() {
        let (advertise, ctrl1000) = ours();
        assert_eq!(resolve(advertise, Advertise(0x0001), ctrl1000, Stat1000(0)), None);
    }

    #[fuchsia::test]
    fn our_advertisement() {
        let mut advertise = Advertise::default();
        advertise.set_selector(1);
        advertise.set_half_10(true);
        advertise.set_full_10(true);
        advertise.set_half_100(true);
        advertise.set_full_100(true);
        advertise.set_pause(true);
        advertise.set_asym_pause(true);
        assert_eq!(advertise, ours().0);
    }
}

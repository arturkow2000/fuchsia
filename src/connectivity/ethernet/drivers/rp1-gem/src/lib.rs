// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Cadence GEM Ethernet controller in the Raspberry Pi RP1, after Linux's
//! `drivers/net/ethernet/cadence/macb_main.c`.
//!
//! It drives queue 0 with DMA straight to and from netdevice's buffers, and polls the PHY for the
//! link.

mod clocks;
mod dma;
mod filter;
mod gem;
mod mdio;
mod netdev;
mod phy;
#[allow(dead_code)]
mod registers;
mod rings;

use fdf_component::{
    Driver, DriverContext, DriverError, Node, NodeBuilder, ServiceOffer, driver_register,
};
use fidl_fuchsia_boot_metadata::MacAddressMetadata;
use fidl_next_fuchsia_hardware_network_driver::Service as NetdevServiceMarker;
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use futures::StreamExt;
use log::{error, info, warn};
use mmio::Mmio;
use pdev::{PdevExt, PlatformDevice};
use zx::Status;

use crate::clocks::Clocks;
use crate::dma::DmaRanges;
use crate::gem::Gem;
use crate::netdev::{Device, NetdevService, SharedDevice};
use crate::phy::PHY_ADDR;
use crate::registers::{CONTROLLER_SIZE, GEM_IDNUM_MIN, GemRegs, MdcDiv};

struct Rp1Gem {
    _node: Node,
    scope: fasync::Scope,
    device: SharedDevice,
    clocks: Clocks,
}
driver_register!(Rp1Gem);

/// Checks the controller and sets up MDIO, with `pclk` at `pclk_hz`. Then sets up the MAC address:
/// `devicetree`'s if there is one, as `macb_probe` does. Returns the MAC address.
async fn probe<M: Mmio>(
    regs: &mut GemRegs<M>,
    pclk_hz: u64,
    devicetree: Option<[u8; 6]>,
) -> Result<[u8; 6], Status> {
    if regs.mmio.len() < CONTROLLER_SIZE {
        error!("The registers are {:#x} bytes, want {CONTROLLER_SIZE:#x}", regs.mmio.len());
        return Err(Status::OUT_OF_RANGE);
    }
    let mid = regs.mid().read();
    if mid.idnum() < GEM_IDNUM_MIN {
        error!("Not a GEM: MID {:#x}", mid.idnum());
        return Err(Status::NOT_SUPPORTED);
    }
    info!("GEM module {:#x} revision {:#x}", mid.idnum(), mid.rev());

    // Like `macb_init_hw`'s `gem_mdc_clk_div` and `macb_mdio_enable`.
    regs.ncfgr_mut().update(|r| r.set_mdc_div(MdcDiv::for_pclk(pclk_hz)));
    regs.ncr_mut().update(|r| r.set_mpe(true));

    // TODO: Pulse the PHY reset GPIO (`phy-reset-gpios`) first, as Linux does.
    match phy_id(regs).await {
        Ok(id) => info!("PHY {PHY_ADDR}: ID {id:#010x}"),
        Err(e) => warn!("Failed to read the ID of PHY {PHY_ADDR}: {e}"),
    }

    let mac = devicetree.unwrap_or_else(|| mac_address(regs));
    set_mac_address(regs, &mac);
    Ok(mac)
}

/// The PHY's OUI, model and revision (`get_phy_c22_id`).
async fn phy_id<M: Mmio>(regs: &mut GemRegs<M>) -> Result<u32, Status> {
    let hi = mdio::read(regs, PHY_ADDR, mdio::MII_PHYSID1).await?;
    let lo = mdio::read(regs, PHY_ADDR, mdio::MII_PHYSID2).await?;
    Ok(u32::from(hi) << 16 | u32::from(lo))
}

/// The MAC address in specific address 1, or a random one if it isn't valid
/// (`macb_get_hwaddr` and `eth_hw_addr_random`).
fn mac_address<M: Mmio>(regs: &GemRegs<M>) -> [u8; 6] {
    let bottom = regs.sa1b().read().addr().to_le_bytes();
    let top = regs.sa1t().read().addr().to_le_bytes();
    let mac = [bottom[0], bottom[1], bottom[2], bottom[3], top[0], top[1]];
    if is_valid_ether_addr(&mac) {
        return mac;
    }
    let mut mac = [0; 6];
    zx::cprng_draw(&mut mac);
    // Unicast, locally administered.
    mac[0] = (mac[0] & !0x01) | 0x02;
    warn!("No MAC address in the controller, using a random one");
    mac
}

/// Puts `mac` in specific address 1, bottom first: writing the top enables it (`macb_set_hwaddr`).
fn set_mac_address<M: Mmio>(regs: &mut GemRegs<M>, mac: &[u8; 6]) {
    regs.sa1b_mut().update(|r| r.set_addr(u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]])));
    regs.sa1t_mut().update(|r| r.set_addr(u16::from_le_bytes([mac[4], mac[5]])));
}

fn is_valid_ether_addr(mac: &[u8; 6]) -> bool {
    mac[0] & 0x01 == 0 && mac.iter().any(|&b| b != 0)
}

/// The MAC address from the devicetree (`of_get_ethdev_address`), which the board driver gives
/// only if it's valid.
async fn devicetree_mac_address(
    pdev: &impl PlatformDevice,
) -> Result<Option<[u8; 6]>, DriverError> {
    let metadata = match pdev.get_typed_metadata::<MacAddressMetadata>().await {
        Ok(metadata) => metadata,
        Err(DriverError::Status(Status::NOT_FOUND)) => return Ok(None),
        Err(e) => {
            error!("Failed to get the MAC address metadata: {e}");
            return Err(e);
        }
    };
    match metadata.mac_address {
        Some(mac) if is_valid_ether_addr(&mac.octets) => Ok(Some(mac.octets)),
        _ => {
            warn!("Ignoring the invalid MAC address metadata");
            Ok(None)
        }
    }
}

impl Driver for Rp1Gem {
    const NAME: &str = "rp1-gem";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let pdev = context.connect_to_pdev()?;
        let node = context.take_node()?;
        let mmio = pdev
            .map_mmio_by_id(0)
            .await
            .inspect_err(|e| error!("Failed to map the GEM registers: {e}"))?;
        let regs = GemRegs::new(mmio);
        let devicetree_mac = devicetree_mac_address(&pdev).await?;
        let ranges = DmaRanges::from_pdev(&pdev).await?;
        let bti =
            pdev.get_bti_by_id(0).await?.inspect_err(|e| error!("Failed to get the BTI: {e}"))?.bti;
        let interrupt = pdev
            .get_interrupt_by_id(0, 0)
            .await?
            .inspect_err(|e| error!("Failed to get the interrupt: {e}"))?
            .irq;

        let mut clocks = Clocks::enable(&context).await?;
        let (gem, mac) = match init(&clocks, regs, devicetree_mac, bti, ranges).await {
            Ok(result) => result,
            Err(status) => {
                clocks.disable().await;
                return Err(status.into());
            }
        };
        let device = Device::new(gem, mac);

        let scope = fasync::Scope::new_with_name(Self::NAME);
        scope.spawn(netdev::serve_interrupt(device.clone(), interrupt));
        scope.spawn(netdev::poll_phy(device.clone()));
        let mut outgoing = ServiceFs::new();
        let offer = ServiceOffer::<NetdevServiceMarker>::new_next()
            .add_default_named_next(
                &mut outgoing,
                "default",
                NetdevService { device: device.clone(), scope: scope.to_handle() },
            )
            .build_driver_offer();
        let result = async {
            node.add_child(NodeBuilder::new(Self::NAME).add_offer(offer).build()).await?;
            context.serve_outgoing(&mut outgoing)?;
            Ok::<_, DriverError>(())
        }
        .await;
        if let Err(e) = result {
            scope.cancel().await;
            device.lock().await.gem.shutdown();
            clocks.disable().await;
            return Err(e);
        }
        scope.spawn(outgoing.collect());

        Ok(Self { _node: node, scope, device, clocks })
    }

    async fn stop(mut self) {
        self.scope.cancel().await;
        // Stop the controller before its clocks.
        self.device.lock().await.gem.shutdown();
        self.clocks.disable().await;
    }
}

/// Checks the controller, then sets it up for the data path. Returns it and its MAC address.
async fn init<M: Mmio>(
    clocks: &Clocks,
    mut regs: GemRegs<M>,
    devicetree_mac: Option<[u8; 6]>,
    bti: zx::Bti,
    ranges: DmaRanges,
) -> Result<(Gem<M>, [u8; 6]), Status> {
    let pclk_hz =
        clocks.pclk_hz().await.inspect_err(|e| error!("Failed to get the rate of pclk: {e}"))?;
    info!("pclk at {pclk_hz} Hz");
    let mac = probe(&mut regs, pclk_hz, devicetree_mac).await?;
    let gem = Gem::new(regs, bti, ranges).await?;
    Ok((gem, mac))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    const NCR: usize = 0x0;
    const NCFGR: usize = 0x4;
    const NSR: usize = 0x8;
    const SA1B: usize = 0x88;
    const SA1T: usize = 0x8c;
    const MID: usize = 0xfc;

    fn regs(size: usize) -> GemRegs<MmioRegion<VmoMemory>> {
        let vmo = zx::Vmo::create(size as u64).unwrap();
        GemRegs::new(
            VmoMapping::map_with_cache_policy(0, size, vmo, zx::CachePolicy::Cached).unwrap(),
        )
    }

    #[fuchsia::test]
    async fn init() {
        let mut regs = regs(CONTROLLER_SIZE);
        regs.mmio.store32(MID, 0x0007_0109);
        regs.mmio.store32(NSR, 1 << 2);
        regs.mmio.store32(SA1B, 0x5634_12d8);
        regs.mmio.store32(SA1T, 0x9a78);
        let mac = probe(&mut regs, 200_000_000, None).await.unwrap();
        assert_eq!(mac, [0xd8, 0x12, 0x34, 0x56, 0x78, 0x9a]);
        // MPE, and DIV96 for RP1's clk_sys at 200 MHz.
        assert_eq!(regs.mmio.load32(NCR), 1 << 4);
        assert_eq!(regs.mmio.load32(NCFGR), 5 << 18);
    }

    #[fuchsia::test]
    async fn devicetree_mac() {
        let mut regs = regs(CONTROLLER_SIZE);
        regs.mmio.store32(MID, 0x0007_0109);
        regs.mmio.store32(NSR, 1 << 2);
        regs.mmio.store32(SA1B, 0x5634_12d8);
        regs.mmio.store32(SA1T, 0x9a78);
        let devicetree = [0x2c, 0xcf, 0x67, 0x01, 0x02, 0x03];
        let mac = probe(&mut regs, 200_000_000, Some(devicetree)).await.unwrap();
        assert_eq!(mac, devicetree);
        assert_eq!(regs.mmio.load32(SA1B), 0x0167_cf2c);
        assert_eq!(regs.mmio.load32(SA1T), 0x0302);
    }

    #[fuchsia::test]
    async fn not_a_gem() {
        let mut regs = regs(CONTROLLER_SIZE);
        regs.mmio.store32(MID, 0x0001_0000);
        assert_eq!(probe(&mut regs, 200_000_000, None).await, Err(Status::NOT_SUPPORTED));
    }

    #[fuchsia::test]
    async fn too_small() {
        let mut regs = regs(0x1000);
        assert_eq!(probe(&mut regs, 200_000_000, None).await, Err(Status::OUT_OF_RANGE));
    }

    #[fuchsia::test]
    async fn random_mac() {
        let mut regs = regs(CONTROLLER_SIZE);
        regs.mmio.store32(MID, 0x0007_0109);
        regs.mmio.store32(NSR, 1 << 2);
        let mac = probe(&mut regs, 200_000_000, None).await.unwrap();
        assert_eq!(mac_address(&regs), mac);
        assert!(is_valid_ether_addr(&mac));
        assert_eq!(mac[0] & 0x03, 0x02);
    }
}

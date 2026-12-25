// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The controller's data path, as Linux's `macb_main.c` runs it with one queue: setting it up
//! (`macb_init_hw`), the link going up and down (`macb_mac_link_up` and `macb_mac_link_down`),
//! receiving (`gem_rx`), transmitting (`macb_start_xmit` and `macb_tx_complete`), and recovering
//! from errors (`macb_tx_error_task` and `macb_hresp_error_task`).
//!
//! The controller reads and writes netdevice's buffers directly: they are pinned with the BTI
//! when netdevice gives their VMO.

use std::collections::{HashMap, VecDeque};

use log::{error, info, warn};
use mmio::Mmio;
use zx::Status;

use crate::dma::{DmaRanges, PinnedVmo};
use crate::filter::{self, RxFilter};
use crate::phy::{self, Link, Speed};
use crate::registers::{
    Dbw, Dcfg1, GemRegs, Idr, Ier, Irqs, MAX_QUEUES, Ncfgr, Pbufrxcut, QueueIdr,
    RX_BUFFER_MULTIPLE, Rsr, Tsr,
};
use crate::rings::{Descriptors, MAX_TX_SEGMENTS, RxRing, RxSlot, TxRing};

/// The size of a receive buffer: a frame of the 1500 byte MTU with its header and FCS, rounded up
/// to [`RX_BUFFER_MULTIPLE`] (`macb_init_rx_buffer_size`). The controller removes the FCS, so a
/// VLAN tagged frame fits too.
pub const RX_BUFFER_SIZE: u32 = 1536;
/// The alignment of a receive buffer: a cache line, so that cleaning and invalidating it doesn't
/// touch anything else.
pub const RX_BUFFER_ALIGNMENT: u64 = 64;
/// The longest frame to transmit, without the FCS the controller appends: `ETH_FRAME_LEN` and a
/// VLAN tag.
pub const MAX_FRAME_LENGTH: u32 = 1518;
/// The longest frame received with jumbo frames (`jumbo_max_len` of `raspberrypi_rp1_config`).
const JUMBO_MAX_LENGTH: u16 = 10240;
/// The length of fixed bursts (`dma_burst_length` of `raspberrypi_rp1_config`).
const DMA_BURST_LENGTH: u8 = 16;
/// The interrupt moderation: 50 us in units of 800 ns (`gem_init_intmod`).
const INTERRUPT_MODERATION: u8 = (1000 * 50 / 800) as u8;
/// How long to wait for transmission to halt (`MACB_HALT_TIMEOUT`).
const HALT_TIMEOUT: zx::MonotonicDuration = zx::MonotonicDuration::from_micros(14000);

/// A receive buffer netdevice gets back: `length` bytes of frame, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RxDone {
    pub id: u32,
    pub length: u32,
}

/// A transmit buffer netdevice gets back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxDone {
    pub id: u32,
    pub status: Result<(), Status>,
}

/// The buffers netdevice gets back.
#[derive(Debug, Default)]
pub struct Completions {
    pub rx: Vec<RxDone>,
    pub tx: Vec<TxDone>,
}

/// A part of a netdevice VMO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub vmo: u8,
    pub offset: u64,
    pub length: u64,
}

pub struct Gem<M: Mmio> {
    regs: GemRegs<M>,
    bti: zx::Bti,
    ranges: DmaRanges,
    descriptors: Descriptors,
    rx: RxRing,
    /// Receive buffers netdevice gave while the ring was full.
    rx_pending: VecDeque<RxSlot>,
    tx: TxRing,
    vmos: HashMap<u8, PinnedVmo>,
    /// Writing `ISR` clears it, rather than reading it (`MACB_CAPS_ISR_CLEAR_ON_WRITE`).
    isr_clear_on_write: bool,
    /// The queues the controller has, bit `q` for queue `q`.
    queues: u8,
    /// netdevice started the data path.
    started: bool,
    link: Option<Link>,
    /// `TSTART` was written while transmitting, so may have been dropped (`tx_pending`).
    tx_pending: bool,
    rx_overruns: u64,
    /// Receive buffers netdevice gave that the controller can't use.
    bad_rx_buffers: u64,
    /// The hardware is stopped and the memory unpinned.
    shut_down: bool,
}

impl<M: Mmio> Gem<M> {
    /// Sets the controller up for the data path (`macb_init_hw`) and the PHY. `regs` must have
    /// MDIO enabled and the MAC address set.
    pub async fn new(regs: GemRegs<M>, bti: zx::Bti, ranges: DmaRanges) -> Result<Self, Status> {
        let dcfg6 = regs.dcfg6().read();
        if !dcfg6.daw64() {
            // RP1 sees memory above 4 GiB.
            error!("The controller doesn't have 64 bit addressing");
            return Err(Status::NOT_SUPPORTED);
        }
        let descriptors = Descriptors::new(&bti, &ranges)?;
        descriptors.init_tieoff();
        let dcfg1 = regs.dcfg1().read();
        let mut gem = Self {
            regs,
            bti,
            ranges,
            descriptors,
            rx: RxRing::new(),
            rx_pending: VecDeque::new(),
            tx: TxRing::new(),
            vmos: HashMap::new(),
            isr_clear_on_write: !dcfg1.irqcor(),
            // Queue 0 is always there (`macb_probe_queues`).
            queues: dcfg6.queues() | 1,
            started: false,
            link: None,
            tx_pending: false,
            rx_overruns: 0,
            bad_rx_buffers: 0,
            shut_down: false,
        };
        info!("{} queues, ISR clear on write: {}", gem.queues.count_ones(), gem.isr_clear_on_write);
        gem.init_hw(dcfg1);
        phy::init(&mut gem.regs).await.inspect_err(|e| error!("Failed to set up the PHY: {e}"))?;
        Ok(gem)
    }

    pub fn link(&self) -> Option<Link> {
        self.link
    }

    /// Sets which frames the controller receives besides broadcasts and frames to its own
    /// address (`macb_set_rx_mode`).
    pub fn set_rx_filter(&mut self, filter: &RxFilter) {
        filter::set(&mut self.regs, filter);
    }

    /// The other queues.
    fn other_queues(&self) -> impl Iterator<Item = usize> + use<M> {
        let queues = self.queues;
        (1..MAX_QUEUES).filter(move |q| queues & (1 << q) != 0).map(|q| q - 1)
    }

    /// Stops the controller and its interrupts (`macb_reset_hw`).
    fn reset_hw(&mut self) {
        self.regs.ncr_mut().update(|r| {
            r.set_re(false);
            r.set_te(false);
            r.set_clrstat(true);
        });
        self.regs.tsr_mut().write(Tsr::ALL);
        self.regs.rsr_mut().write(Rsr::ALL);
        self.regs.pbufrxcut_mut().write(Pbufrxcut::default());

        let mut idr = Idr::default();
        idr.set_irqs(Irqs::ALL);
        self.regs.idr_mut().write(idr);
        let isr = self.regs.isr().read();
        if self.isr_clear_on_write {
            let mut clear = isr;
            clear.set_irqs(Irqs::ALL);
            self.regs.isr_mut().write(clear);
        }
        for q in self.other_queues() {
            let mut idr = QueueIdr::default();
            idr.set_irqs(Irqs::ALL);
            self.regs.queue_idr_mut().write(q, idr);
            let isr = self.regs.queue_isr().read(q);
            if self.isr_clear_on_write {
                let mut clear = isr;
                clear.set_irqs(Irqs::ALL);
                self.regs.queue_isr_mut().write(q, clear);
            }
        }
    }

    /// `macb_init_hw`, and the user I/O setup of `macb_init`.
    fn init_hw(&mut self, dcfg1: Dcfg1) {
        self.reset_hw();

        let mdc_div = self.regs.ncfgr().read().mdc_div();
        let mut ncfgr = Ncfgr::default();
        ncfgr.set_mdc_div(mdc_div);
        // Nothing to skip: arm64's NET_IP_ALIGN is 0.
        ncfgr.set_rbof(0);
        ncfgr.set_drfcs(true);
        ncfgr.set_jframe(true);
        ncfgr.set_dbw(Dbw::for_dcfg1(dcfg1));
        self.regs.ncfgr_mut().write(ncfgr);
        filter::set(&mut self.regs, &RxFilter::default());
        self.regs.jml_mut().update(|r| r.set_length(JUMBO_MAX_LENGTH));

        // `gem_init_axi`. TODO: Get these from the devicetree's `cdns,ar2r-max-pipe`,
        // `cdns,aw2w-max-pipe` and `cdns,use-aw2b-fill` rather than RP1's.
        self.regs.amp_mut().update(|r| {
            r.set_ar2r_max_pipe(8);
            r.set_aw2w_max_pipe(8);
            r.set_aw2b_fill(true);
        });
        self.regs.intmod_mut().update(|r| {
            r.set_rx(INTERRUPT_MODERATION);
            r.set_tx(INTERRUPT_MODERATION);
        });

        // `macb_configure_dma`.
        self.regs.dmacfg_mut().update(|r| {
            r.set_rxbs((RX_BUFFER_SIZE as usize / RX_BUFFER_MULTIPLE) as u8);
            r.set_fbldo(DMA_BURST_LENGTH);
            r.set_txpbms(true);
            r.set_rxbms(3);
            r.set_endia_pkt(false);
            r.set_endia_desc(false);
            r.set_txcoen(false);
            r.set_rxext(false);
            r.set_txext(false);
            r.set_addr64(true);
        });

        self.regs.usrio_mut().update(|r| r.set_rgmii(true));
    }

    /// Points the controller at the start of the rings, and the other queues at the tie off
    /// descriptor (`macb_init_buffers`). Only while receiving and transmitting are off.
    fn init_buffers(&mut self) {
        let rx = self.descriptors.rx_ring_address();
        let tx = self.descriptors.tx_ring_address();
        let tieoff = self.descriptors.tieoff_address() as u32;
        self.regs.rbqp_mut().update(|r| r.set_addr(rx as u32));
        self.regs.rbqph_mut().update(|r| r.set_addr((rx >> 32) as u32));
        self.regs.tbqp_mut().update(|r| r.set_addr(tx as u32));
        self.regs.tbqph_mut().update(|r| r.set_addr((tx >> 32) as u32));
        // Linux uses every queue, so ties off only to suspend. Leaving one at 0 would have the
        // controller read whatever is at 0.
        for q in self.other_queues() {
            self.regs.queue_rbqp_mut().update(q, |r| r.set_addr(tieoff));
            self.regs.queue_tbqp_mut().update(q, |r| r.set_addr(tieoff));
        }
    }

    /// Starts receiving and transmitting on `link` (`macb_mac_link_up`). The controller reaches
    /// RP1's tx_clk itself (`MACB_CAPS_CLK_HW_CHG`).
    fn enable(&mut self, link: Link) {
        self.regs.ncfgr_mut().update(|r| {
            r.set_spd(link.speed == Speed::Mbps100);
            r.set_fd(link.full_duplex);
            r.set_gbe(link.speed == Speed::Mbps1000);
            r.set_pae(link.rx_pause);
        });
        let mut ier = Ier::default();
        ier.set_irqs(Irqs::enabled());
        self.regs.ier_mut().write(ier);
        self.regs.ncr_mut().update(|r| {
            r.set_re(true);
            r.set_te(true);
        });
    }

    /// Stops receiving and transmitting (`macb_mac_link_down`).
    fn disable(&mut self) {
        let mut idr = Idr::default();
        idr.set_irqs(Irqs::enabled());
        self.regs.idr_mut().write(idr);
        self.regs.ncr_mut().update(|r| {
            r.set_re(false);
            r.set_te(false);
        });
    }

    /// Hands every frame being transmitted back, those the controller sent as such and the rest
    /// with `status`, and points the controller at the start of the ring.
    fn flush_tx(&mut self, status: Status, done: &mut Completions) {
        self.reap_tx(done);
        let frames = self.tx.reset(&self.descriptors);
        done.tx.extend(frames.into_iter().map(|f| TxDone { id: f.id, status: Err(status) }));
        let tx = self.descriptors.tx_ring_address();
        self.regs.tbqp_mut().update(|r| r.set_addr(tx as u32));
        self.regs.tbqph_mut().update(|r| r.set_addr((tx >> 32) as u32));
    }

    /// Starts the data path (`macb_open`).
    pub fn start(&mut self) -> Result<(), Status> {
        if self.started {
            return Err(Status::ALREADY_BOUND);
        }
        let stale = self.rx.reset(&self.descriptors);
        assert!(stale.is_empty(), "receive buffers outlived the data path");
        assert!(self.tx.reset(&self.descriptors).is_empty());
        self.init_buffers();
        self.started = true;
        self.refill_rx();
        if let Some(link) = self.link {
            self.enable(link);
        }
        Ok(())
    }

    /// Stops the data path and hands every buffer back (`macb_close`).
    pub fn stop(&mut self, done: &mut Completions) {
        if !self.started {
            return;
        }
        self.disable();
        self.started = false;
        self.flush_tx(Status::UNAVAILABLE, done);
        let slots = self.rx.reset(&self.descriptors);
        done.rx.extend(
            slots
                .into_iter()
                .chain(self.rx_pending.drain(..))
                .map(|s| RxDone { id: s.id, length: 0 }),
        );
        self.tx_pending = false;
    }

    /// Polls the PHY. Returns whether the link changed.
    pub async fn poll_phy(&mut self, done: &mut Completions) -> Result<bool, Status> {
        let link = phy::poll(&mut self.regs, self.link.is_some()).await?;
        if link == self.link {
            return Ok(false);
        }
        match link {
            Some(l) => info!(
                "Link up: {:?}, {} duplex{}",
                l.speed,
                if l.full_duplex { "full" } else { "half" },
                if l.rx_pause { ", pause" } else { "" }
            ),
            None => info!("Link down"),
        }
        if self.started {
            if self.link.is_some() {
                self.disable();
                // Clearing TE points the controller at the start of the ring: unlike Linux
                // (`gem_shuffle_tx_rings`), give the frames back rather than keeping them.
                self.flush_tx(Status::UNAVAILABLE, done);
            }
            if let Some(link) = link {
                self.enable(link);
            }
        }
        self.link = link;
        Ok(true)
    }

    pub fn prepare_vmo(&mut self, id: u8, vmo: zx::Vmo) -> Result<(), Status> {
        if self.vmos.contains_key(&id) {
            return Err(Status::ALREADY_BOUND);
        }
        let pinned = PinnedVmo::pin(&self.bti, vmo)
            .inspect_err(|e| error!("Failed to pin VMO {id}: {e}"))?;
        self.vmos.insert(id, pinned);
        Ok(())
    }

    pub fn release_vmo(&mut self, id: u8) {
        let Some(pinned) = self.vmos.remove(&id) else {
            warn!("Released unknown VMO {id}");
            return;
        };
        if self.rx.uses(id) || self.rx_pending.iter().any(|s| s.vmo == id) || self.tx.uses(id) {
            // netdevice gets every buffer back first. Dropping the PMT quarantines the pages.
            error!("Released VMO {id} while the controller has buffers in it");
            drop(pinned);
            return;
        }
        // SAFETY: The controller has no buffers in the VMO.
        unsafe { pinned.unpin() };
    }

    /// Gives the controller the receive buffer `id`, or hands it back if it can't use it.
    pub fn queue_rx_space(&mut self, id: u32, region: Region, done: &mut Completions) {
        if !self.started {
            done.rx.push(RxDone { id, length: 0 });
            return;
        }
        match self.rx_slot(id, region) {
            Ok(slot) if self.rx.is_full() => self.rx_pending.push_back(slot),
            Ok(slot) => self.rx.post(&self.descriptors, slot),
            Err(e) => {
                if self.bad_rx_buffers == 0 {
                    warn!("Can't receive into {region:?}: {e}");
                }
                self.bad_rx_buffers += 1;
                done.rx.push(RxDone { id, length: 0 });
            }
        }
    }

    fn rx_slot(&self, id: u32, region: Region) -> Result<RxSlot, Status> {
        if region.length < RX_BUFFER_SIZE.into() {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        let vmo = self.vmos.get(&region.vmo).ok_or(Status::NOT_FOUND)?;
        let segments = vmo.segments::<1>(region.offset, RX_BUFFER_SIZE, &self.ranges)?;
        // The controller writes a buffer as one.
        let segment = segments.and_then(|s| s.first().copied()).ok_or(Status::NOT_SUPPORTED)?;
        if segment.device_address % RX_BUFFER_ALIGNMENT != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        // Nothing the CPU cached may be written over what the controller writes.
        vmo.clean_invalidate(region.offset, RX_BUFFER_SIZE)?;
        Ok(RxSlot {
            id,
            vmo: region.vmo,
            offset: region.offset,
            device_address: segment.device_address,
        })
    }

    fn refill_rx(&mut self) {
        while !self.rx.is_full() {
            let Some(slot) = self.rx_pending.pop_front() else { break };
            self.rx.post(&self.descriptors, slot);
        }
    }

    /// Hands back what the controller received (`gem_rx`).
    fn reap_rx(&mut self, done: &mut Completions) {
        while let Some((slot, status)) = self.rx.reap(&self.descriptors) {
            let length = if status.sof() && status.eof() {
                u32::from(status.length())
            } else {
                // A frame longer than a buffer.
                warn!("Dropping a frame that isn't whole in one buffer: {status:?}");
                0
            };
            if let Some(vmo) = self.vmos.get(&slot.vmo) {
                // Drop what the CPU fetched while the controller was writing.
                if let Err(e) = vmo.clean_invalidate(slot.offset, RX_BUFFER_SIZE) {
                    error!("Failed to invalidate a receive buffer: {e}");
                }
            }
            done.rx.push(RxDone { id: slot.id, length });
        }
        self.refill_rx();
    }

    /// Adds the frame `id` in `region` to the transmit ring. Call [`Self::kick_tx`] after.
    pub fn queue_tx(&mut self, id: u32, region: Region, done: &mut Completions) {
        if let Err(status) = self.post_tx(id, region) {
            done.tx.push(TxDone { id, status: Err(status) });
        }
    }

    fn post_tx(&mut self, id: u32, region: Region) -> Result<(), Status> {
        if !self.started || self.link.is_none() {
            return Err(Status::UNAVAILABLE);
        }
        let length = u32::try_from(region.length).map_err(|_| Status::INVALID_ARGS)?;
        if length == 0 || length > MAX_FRAME_LENGTH {
            return Err(Status::INVALID_ARGS);
        }
        let vmo = self.vmos.get(&region.vmo).ok_or(Status::NOT_FOUND)?;
        let segments = vmo
            .segments::<MAX_TX_SEGMENTS>(region.offset, length, &self.ranges)?
            .ok_or(Status::NOT_SUPPORTED)?;
        if !self.tx.has_room(segments.len()) {
            return Err(Status::NO_RESOURCES);
        }
        vmo.clean(region.offset, length)?;
        self.tx.post(&self.descriptors, id, region.vmo, &segments);
        Ok(())
    }

    /// Tells the controller to transmit what's in the ring (`macb_start_xmit`).
    pub fn kick_tx(&mut self) {
        if self.tx.is_empty() {
            return;
        }
        // The descriptors must be visible before TSTART.
        dma_buffer::device_write_barrier();
        // TSTART may be dropped while transmitting: check for frames left when done.
        if self.regs.tsr().read().tgo() {
            self.tx_pending = true;
        }
        self.regs.ncr_mut().update(|r| r.set_tstart(true));
    }

    fn reap_tx(&mut self, done: &mut Completions) {
        while let Some((frame, ctrl)) = self.tx.reap(&self.descriptors) {
            let status = if ctrl.buf_exhausted() || ctrl.underrun() || ctrl.error() {
                Err(Status::IO)
            } else {
                Ok(())
            };
            done.tx.push(TxDone { id: frame.id, status });
        }
    }

    /// Tells the controller to go on if it stopped short of the end of the ring
    /// (`macb_tx_restart`).
    fn restart_tx(&mut self) {
        if self.tx.is_empty() {
            return;
        }
        let at = self.descriptors.tx_index(self.regs.tbqp().read().addr());
        if at != self.tx.head() {
            self.regs.ncr_mut().update(|r| r.set_tstart(true));
        }
    }

    /// Halts transmission (`macb_halt_tx`). Returns whether it did in time.
    async fn halt_tx(&mut self) -> bool {
        self.regs.ncr_mut().update(|r| r.set_thalt(true));
        let deadline = zx::MonotonicInstant::after(HALT_TIMEOUT);
        loop {
            if !self.regs.tsr().read().tgo() {
                return true;
            }
            if zx::MonotonicInstant::get() >= deadline {
                return false;
            }
            fuchsia_async::yield_now().await;
        }
    }

    /// Recovers from a transmit error: hands back every frame, and starts over at the start of the
    /// ring (`macb_tx_error_task`).
    async fn tx_error(&mut self, done: &mut Completions) {
        let halted = self.halt_tx().await;
        if !halted {
            error!("Timed out halting transmission");
            self.regs.ncr_mut().update(|r| r.set_te(false));
        }
        self.flush_tx(Status::IO, done);
        let tsr = self.regs.tsr().read();
        self.regs.tsr_mut().write(tsr);
        let mut ier = Ier::default();
        ier.set_irqs(Irqs::tx());
        self.regs.ier_mut().write(ier);
        if !halted {
            self.regs.ncr_mut().update(|r| r.set_te(true));
        }
        self.regs.ncr_mut().update(|r| r.set_tstart(true));
    }

    /// Recovers from a DMA bus error: starts both rings over (`macb_hresp_error_task`).
    fn hresp_error(&mut self, done: &mut Completions) {
        self.disable();
        self.flush_tx(Status::IO, done);
        // The buffers go back in the ring in order. What the controller received in them is lost.
        let slots = self.rx.reset(&self.descriptors);
        for slot in slots {
            self.rx.post(&self.descriptors, slot);
        }
        self.init_buffers();
        if let Some(link) = self.link {
            self.enable(link);
        }
    }

    /// Handles the controller's interrupt (`macb_interrupt` and the NAPI polls).
    pub async fn handle_interrupt(&mut self, done: &mut Completions) {
        loop {
            let isr = self.regs.isr().read();
            let status = isr.irqs();
            if status.is_empty() {
                return;
            }
            if self.isr_clear_on_write {
                self.regs.isr_mut().write(isr);
            }
            if !self.started {
                let mut idr = Idr::default();
                idr.set_irqs(Irqs::ALL);
                self.regs.idr_mut().write(idr);
                continue;
            }

            if status.intersects(Irqs::rx()) {
                if status.rovr() {
                    // The controller dropped a frame.
                    if self.rx_overruns == 0 {
                        warn!("Receive overrun");
                    }
                    self.rx_overruns += 1;
                }
                self.reap_rx(done);
            }
            if status.tcomp() || status.txubr() {
                self.reap_tx(done);
                if status.txubr() || self.tx_pending {
                    self.tx_pending = false;
                    self.restart_tx();
                }
            }
            if status.intersects(Irqs::tx_err()) {
                error!("Transmit error: {status:?}");
                self.tx_error(done).await;
            }
            if status.hresp() {
                error!("DMA bus error");
                self.hresp_error(done);
            }
        }
    }

    /// Stops the controller and unpins its memory. Buffers aren't handed back.
    pub fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        self.started = false;
        self.reset_hw();
        self.rx.reset(&self.descriptors);
        self.rx_pending.clear();
        self.tx.reset(&self.descriptors);
        // SAFETY: The controller is stopped.
        unsafe { self.descriptors.unpin() };
        for (_, pinned) in self.vmos.drain() {
            // SAFETY: The controller is stopped.
            unsafe { pinned.unpin() };
        }
    }
}

impl<M: Mmio> Drop for Gem<M> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

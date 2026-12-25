// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The DMA descriptor rings of queue 0, as Linux's `macb_main.c` drives them.
//!
//! With 64 bit addressing and no timestamps, a descriptor is 4 words (`macb_dma_desc` and
//! `macb_dma_desc_64`): the low address and flags, the control and status, the high address, and an
//! unused word. The rings and the descriptor that ties off the other queues share one uncached
//! buffer, as every queue's descriptors must have the same high 32 address bits (`TBQPH` and
//! `RBQPH`).

use std::collections::VecDeque;

use dma_buffer::{
    CacheOptions, ContiguousBuffer, DmaU32, SharedContiguousBuffer, device_read_barrier,
    device_write_barrier,
};
use zx::Status;

use crate::dma::{DmaRanges, Segment};
use crate::registers::{RxAddr, RxStatus, TxCtrl};

/// The words of a descriptor.
const ADDR: usize = 0;
const CTRL: usize = 1;
const ADDRH: usize = 2;
const DESC_WORDS: usize = 4;
const DESC_SIZE: usize = DESC_WORDS * size_of::<u32>();

/// The receive descriptors, and so the most receive buffers netdevice gives at once. Linux has
/// 512.
pub const RX_RING_SIZE: usize = 128;
/// The most frames netdevice gives to transmit at once.
pub const TX_DEPTH: usize = 128;
/// The most descriptors a frame takes: a frame that crosses a page boundary between pages that
/// aren't physically contiguous takes two.
pub const MAX_TX_SEGMENTS: usize = 2;
/// The transmit descriptors, as many as Linux has (`DEFAULT_TX_RING_SIZE`).
pub const TX_RING_SIZE: usize = 512;
// The most frames take their descriptors and the used one after them.
const _: () = assert!(TX_DEPTH * MAX_TX_SEGMENTS < TX_RING_SIZE);

const RX_RING_OFFSET: usize = 0;
const TX_RING_OFFSET: usize = RX_RING_OFFSET + RX_RING_SIZE * DESC_SIZE;
const TIEOFF_OFFSET: usize = TX_RING_OFFSET + TX_RING_SIZE * DESC_SIZE;
const SIZE: usize = TIEOFF_OFFSET + DESC_SIZE;
/// Aligned to its size rounded up, the buffer doesn't cross a 4 GiB boundary.
const ALIGN_LOG2: u32 = SIZE.next_power_of_two().trailing_zeros();

/// The low and high 32 bits of an address.
fn split(address: u64) -> (u32, u32) {
    (address as u32, (address >> 32) as u32)
}

/// The descriptors, in memory the controller reads and writes.
pub struct Descriptors {
    /// `None` once unpinned.
    buffer: Option<SharedContiguousBuffer<DmaU32>>,
    device_address: u64,
}

impl Descriptors {
    pub fn new(bti: &zx::Bti, ranges: &DmaRanges) -> Result<Self, Status> {
        let buffer = ContiguousBuffer::new_with_options(
            bti,
            &fuchsia_runtime::vmar_root_self(),
            SIZE,
            ALIGN_LOG2,
            CacheOptions::Disabled,
        )?
        .into_shared::<DmaU32>();
        let device_address = ranges.device_address(buffer.phys() as u64, SIZE as u64);
        let device_address = match device_address {
            // The rings must share their high 32 bits.
            Ok(address) if split(address).1 == split(address + SIZE as u64 - 1).1 => address,
            result => {
                log::error!("Can't put the descriptors at {result:?}");
                // SAFETY: The controller doesn't know about the buffer.
                let _ = unsafe { buffer.unpin() };
                return Err(Status::OUT_OF_RANGE);
            }
        };
        Ok(Self { buffer: Some(buffer), device_address })
    }

    fn desc(&self, offset: usize) -> &[DmaU32] {
        let words = self.buffer.as_ref().expect("the descriptors are pinned").as_slice();
        let start = offset / size_of::<u32>();
        &words[start..start + DESC_WORDS]
    }

    fn rx(&self, index: usize) -> &[DmaU32] {
        self.desc(RX_RING_OFFSET + index * DESC_SIZE)
    }

    fn tx(&self, index: usize) -> &[DmaU32] {
        self.desc(TX_RING_OFFSET + index * DESC_SIZE)
    }

    pub fn rx_ring_address(&self) -> u64 {
        self.device_address + RX_RING_OFFSET as u64
    }

    pub fn tx_ring_address(&self) -> u64 {
        self.device_address + TX_RING_OFFSET as u64
    }

    /// A descriptor that is used and wraps, both as a receive and as a transmit descriptor, for
    /// queues the driver doesn't use (`macb_init_tieoff`).
    pub fn tieoff_address(&self) -> u64 {
        self.device_address + TIEOFF_OFFSET as u64
    }

    /// The index of the transmit descriptor at the controller's address `tbqp`, in the low 32 bits.
    pub fn tx_index(&self, tbqp: u32) -> usize {
        let start = split(self.tx_ring_address()).0;
        tbqp.wrapping_sub(start) as usize / DESC_SIZE
    }

    /// Ties off the other queues (`macb_init_tieoff`).
    pub fn init_tieoff(&self) {
        let desc = self.desc(TIEOFF_OFFSET);
        let mut addr = RxAddr::default();
        addr.set_used(true);
        addr.set_wrap(true);
        let mut ctrl = TxCtrl::default();
        ctrl.set_used(true);
        ctrl.set_wrap(true);
        desc[ADDRH].store_relaxed(0);
        desc[CTRL].store_relaxed(ctrl.0);
        desc[ADDR].store_relaxed(addr.0);
        device_write_barrier();
    }

    /// Unpins the descriptors.
    ///
    /// # Safety
    ///
    /// The controller must not access the descriptors any more.
    pub unsafe fn unpin(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            // SAFETY: The caller guarantees the controller is done with the descriptors.
            if let Err(e) = unsafe { buffer.unpin() } {
                log::error!("Failed to unpin the descriptors: {e}");
            }
        }
    }
}

/// A receive buffer in the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RxSlot {
    /// The netdevice buffer.
    pub id: u32,
    pub vmo: u8,
    pub offset: u64,
    /// Where the controller sees the buffer.
    pub device_address: u64,
}

/// The receive ring: the controller fills buffers in order from `head`, the driver gives buffers
/// after the last one it gave.
pub struct RxRing {
    slots: Vec<Option<RxSlot>>,
    head: usize,
    posted: usize,
}

impl RxRing {
    pub fn new() -> Self {
        Self { slots: vec![None; RX_RING_SIZE], head: 0, posted: 0 }
    }

    /// Takes every buffer back, in order, and gives every descriptor to the driver, for the
    /// controller to start at the first one (`gem_init_rx_ring`).
    pub fn reset(&mut self, desc: &Descriptors) -> Vec<RxSlot> {
        let slots = (0..RX_RING_SIZE)
            .filter_map(|i| self.slots[(self.head + i) % RX_RING_SIZE].take())
            .collect();
        for i in 0..RX_RING_SIZE {
            let d = desc.rx(i);
            let mut addr = RxAddr::default();
            addr.set_used(true);
            addr.set_wrap(i == RX_RING_SIZE - 1);
            d[CTRL].store_relaxed(0);
            d[ADDRH].store_relaxed(0);
            d[ADDR].store_relaxed(addr.0);
        }
        device_write_barrier();
        self.head = 0;
        self.posted = 0;
        slots
    }

    pub fn is_full(&self) -> bool {
        self.posted == RX_RING_SIZE
    }

    /// Whether a buffer of `vmo` is in the ring.
    pub fn uses(&self, vmo: u8) -> bool {
        self.slots.iter().flatten().any(|s| s.vmo == vmo)
    }

    /// Gives the controller `slot` (`gem_rx_refill`).
    pub fn post(&mut self, desc: &Descriptors, slot: RxSlot) {
        assert!(!self.is_full());
        let index = (self.head + self.posted) % RX_RING_SIZE;
        let d = desc.rx(index);
        let (lo, hi) = split(slot.device_address);
        let mut addr = RxAddr::default();
        addr.set_addr(lo >> 2);
        addr.set_wrap(index == RX_RING_SIZE - 1);
        d[CTRL].store_relaxed(0);
        // Clearing USED gives the descriptor to the controller: the rest must be visible first.
        device_write_barrier();
        d[ADDRH].store_relaxed(hi);
        device_write_barrier();
        d[ADDR].store_release(addr.0);
        self.slots[index] = Some(slot);
        self.posted += 1;
    }

    /// Takes the next buffer the controller filled, and its status (`gem_rx`).
    pub fn reap(&mut self, desc: &Descriptors) -> Option<(RxSlot, RxStatus)> {
        if self.posted == 0 {
            return None;
        }
        let d = desc.rx(self.head);
        if !RxAddr(d[ADDR].load_acquire()).used() {
            return None;
        }
        // Read the status after USED.
        device_read_barrier();
        let status = RxStatus(d[CTRL].load_relaxed());
        let slot = self.slots[self.head].take().expect("a posted descriptor has a buffer");
        self.head = (self.head + 1) % RX_RING_SIZE;
        self.posted -= 1;
        Some((slot, status))
    }
}

/// A frame in the transmit ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxFrame {
    /// The netdevice buffer.
    pub id: u32,
    pub vmo: u8,
    first: usize,
    count: usize,
}

/// The transmit ring: the driver adds frames at `head`, behind which the controller transmits
/// them in order. The descriptor at `head` is always used, so that the controller stops there.
pub struct TxRing {
    frames: VecDeque<TxFrame>,
    head: usize,
    used: usize,
}

impl TxRing {
    pub fn new() -> Self {
        Self { frames: VecDeque::new(), head: 0, used: 0 }
    }

    /// Takes every frame back, and gives every descriptor to the driver, for the controller to
    /// start at the first one (`gem_init_rings` and `macb_tx_error_task`).
    pub fn reset(&mut self, desc: &Descriptors) -> Vec<TxFrame> {
        for i in 0..TX_RING_SIZE {
            let d = desc.tx(i);
            let mut ctrl = TxCtrl::default();
            ctrl.set_used(true);
            ctrl.set_wrap(i == TX_RING_SIZE - 1);
            d[ADDR].store_relaxed(0);
            d[ADDRH].store_relaxed(0);
            d[CTRL].store_relaxed(ctrl.0);
        }
        device_write_barrier();
        self.head = 0;
        self.used = 0;
        self.frames.drain(..).collect()
    }

    /// Whether a frame of `segments` descriptors fits, with the used descriptor after it.
    pub fn has_room(&self, segments: usize) -> bool {
        self.used + segments < TX_RING_SIZE
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The descriptor the next frame goes in.
    pub fn head(&self) -> usize {
        self.head
    }

    /// Whether a frame of `vmo` is in the ring.
    pub fn uses(&self, vmo: u8) -> bool {
        self.frames.iter().any(|f| f.vmo == vmo)
    }

    /// Adds the frame `id` in `segments` of `vmo`. The controller sends it once told to
    /// (`macb_tx_map`).
    pub fn post(&mut self, desc: &Descriptors, id: u32, vmo: u8, segments: &[Segment]) {
        let count = segments.len();
        assert!(count > 0 && self.has_room(count));
        // Mark the end of the queue first...
        let end = (self.head + count) % TX_RING_SIZE;
        let mut ctrl = TxCtrl::default();
        ctrl.set_used(true);
        ctrl.set_wrap(end == TX_RING_SIZE - 1);
        desc.tx(end)[CTRL].store_relaxed(ctrl.0);
        // ...then give the frame's descriptors to the controller, the first one last.
        for (i, segment) in segments.iter().enumerate().rev() {
            let index = (self.head + i) % TX_RING_SIZE;
            let d = desc.tx(index);
            let (lo, hi) = split(segment.device_address);
            d[ADDR].store_relaxed(lo);
            d[ADDRH].store_relaxed(hi);
            let mut ctrl = TxCtrl::default();
            // Frames are at most `MAX_FRAME_LENGTH` bytes.
            ctrl.set_length(segment.length as u16);
            ctrl.set_last(i == count - 1);
            ctrl.set_wrap(index == TX_RING_SIZE - 1);
            // The address must be visible before USED is clear.
            device_write_barrier();
            d[CTRL].store_release(ctrl.0);
        }
        self.frames.push_back(TxFrame { id, vmo, first: self.head, count });
        self.head = end;
        self.used += count;
    }

    /// Takes the next frame the controller is done with, and the status it wrote in the frame's
    /// first descriptor (`macb_tx_complete`).
    pub fn reap(&mut self, desc: &Descriptors) -> Option<(TxFrame, TxCtrl)> {
        let frame = *self.frames.front()?;
        let ctrl = TxCtrl(desc.tx(frame.first)[CTRL].load_acquire());
        if !ctrl.used() {
            return None;
        }
        device_read_barrier();
        self.frames.pop_front();
        self.used -= frame.count;
        Some((frame, ctrl))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fake_bti::FakeBti;

    /// Where the fake BTI says the descriptors are, as the controller sees them.
    const DEVICE_ADDRESS: u64 = 0x10_0000_0000;

    fn descriptors(bti: &FakeBti) -> Descriptors {
        let ranges = DmaRanges::from_triples(&[DEVICE_ADDRESS as i64, 0, 0x10_0000_0000]).unwrap();
        Descriptors::new(bti, &ranges).unwrap()
    }

    fn words(d: &[DmaU32]) -> [u32; 3] {
        [d[ADDR].load_relaxed(), d[CTRL].load_relaxed(), d[ADDRH].load_relaxed()]
    }

    fn slot(id: u32) -> RxSlot {
        let offset = u64::from(id) * 2048;
        RxSlot { id, vmo: 1, offset, device_address: 0x10_2000_0000 + offset }
    }

    #[fuchsia::test]
    fn layout() {
        let bti = FakeBti::create().unwrap();
        let mut desc = descriptors(&bti);
        let base = DEVICE_ADDRESS + FakeBti::phys_addr() as u64;
        assert_eq!(desc.rx_ring_address(), base);
        assert_eq!(desc.tx_ring_address(), base + 128 * 16);
        assert_eq!(desc.tieoff_address(), base + (128 + 512) * 16);
        assert_eq!(desc.tx_index(split(base + 128 * 16 + 5 * 16).0), 5);
        desc.init_tieoff();
        // RX_WRAP | RX_USED, and TX_WRAP | TX_USED.
        assert_eq!(words(desc.desc(TIEOFF_OFFSET)), [0x3, 0xc000_0000, 0]);
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { desc.unpin() };
    }

    #[fuchsia::test]
    fn rx() {
        let bti = FakeBti::create().unwrap();
        let mut desc = descriptors(&bti);
        let mut ring = RxRing::new();
        assert_eq!(ring.reset(&desc), []);
        assert_eq!(words(desc.rx(0)), [0x1, 0, 0]);
        assert_eq!(words(desc.rx(RX_RING_SIZE - 1)), [0x3, 0, 0]);
        assert_eq!(ring.reap(&desc), None);

        ring.post(&desc, slot(0));
        ring.post(&desc, slot(1));
        assert!(ring.uses(1));
        assert_eq!(words(desc.rx(0)), [0x2000_0000, 0, 0x10]);
        assert_eq!(ring.reap(&desc), None);

        // The controller receives a 60 byte frame in the first buffer: SOF | EOF.
        desc.rx(0)[CTRL].store_relaxed(0xc000 | 60);
        desc.rx(0)[ADDR].store_relaxed(0x2000_0001);
        let (s, status) = ring.reap(&desc).unwrap();
        assert_eq!(s, slot(0));
        assert!(status.sof() && status.eof());
        assert_eq!(status.length(), 60);
        assert_eq!(ring.reap(&desc), None);

        // The rest come back in order.
        ring.post(&desc, slot(2));
        assert_eq!(ring.reset(&desc), [slot(1), slot(2)]);
        assert!(!ring.uses(1));
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { desc.unpin() };
    }

    #[fuchsia::test]
    fn rx_wraps() {
        let bti = FakeBti::create().unwrap();
        let mut desc = descriptors(&bti);
        let mut ring = RxRing::new();
        ring.reset(&desc);
        for id in 0..RX_RING_SIZE as u32 {
            ring.post(&desc, slot(id));
        }
        assert!(ring.is_full());
        // The last descriptor keeps WRAP.
        assert_eq!(words(desc.rx(RX_RING_SIZE - 1))[0] & 0x3, 0x2);
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { desc.unpin() };
    }

    #[fuchsia::test]
    fn tx() {
        let bti = FakeBti::create().unwrap();
        let mut desc = descriptors(&bti);
        let mut ring = TxRing::new();
        assert_eq!(ring.reset(&desc), []);
        assert_eq!(words(desc.tx(0)), [0, 0x8000_0000, 0]);
        assert_eq!(words(desc.tx(TX_RING_SIZE - 1)), [0, 0xc000_0000, 0]);

        let segments = [
            Segment { device_address: 0x10_2000_0f00, length: 0x100 },
            Segment { device_address: 0x10_3000_0000, length: 0x20 },
        ];
        ring.post(&desc, 7, 1, &segments);
        assert_eq!(ring.head(), 2);
        assert!(ring.uses(1));
        assert_eq!(words(desc.tx(0)), [0x2000_0f00, 0x100, 0x10]);
        // TX_LAST.
        assert_eq!(words(desc.tx(1)), [0x3000_0000, 0x8000 | 0x20, 0x10]);
        // The end of the queue.
        assert_eq!(words(desc.tx(2))[1], 0x8000_0000);
        assert_eq!(ring.reap(&desc), None);

        // The controller sets USED in the first descriptor.
        desc.tx(0)[CTRL].store_relaxed(0x8000_0100);
        let (frame, ctrl) = ring.reap(&desc).unwrap();
        assert_eq!(frame.id, 7);
        assert!(!ctrl.error());
        assert!(ring.is_empty());
        assert!(ring.has_room(TX_RING_SIZE - 1));
        assert!(!ring.has_room(TX_RING_SIZE));
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { desc.unpin() };
    }

    #[fuchsia::test]
    fn tx_wraps() {
        let bti = FakeBti::create().unwrap();
        let mut desc = descriptors(&bti);
        let mut ring = TxRing::new();
        ring.reset(&desc);
        let segment = [Segment { device_address: 0x10_2000_0000, length: 60 }];
        for id in 0..TX_RING_SIZE as u32 - 1 {
            ring.post(&desc, id, 1, &segment);
            desc.tx(ring.head() - 1)[CTRL].store_relaxed(0x8000_0000);
            assert!(ring.reap(&desc).is_some());
        }
        assert_eq!(ring.head(), TX_RING_SIZE - 1);
        ring.post(&desc, 1000, 1, &segment);
        // TX_WRAP | TX_LAST, and the end of the queue is back at the start.
        assert_eq!(words(desc.tx(TX_RING_SIZE - 1))[1], 0x4000_8000 | 60);
        assert_eq!(words(desc.tx(0))[1], 0x8000_0000);
        assert_eq!(ring.head(), 0);
        assert_eq!(ring.reset(&desc).iter().map(|f| f.id).collect::<Vec<_>>(), [1000]);
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { desc.unpin() };
    }
}

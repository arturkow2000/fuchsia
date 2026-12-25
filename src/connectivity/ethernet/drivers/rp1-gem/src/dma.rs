// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The addresses the controller sees memory at, and the netdevice VMOs it reads and writes.
//!
//! RP1 reaches memory through the PCIe root port's inbound windows, so the address it uses for a
//! page isn't the page's physical address. The board driver works out the translation from the
//! devicetree's `dma-ranges` (as Linux's `dma_map_*` would) and gives it as metadata.

use fdf_component::DriverError;
use log::error;
use pdev::PlatformDevice;
use serde::Deserialize;
use zx::Status;
use zx::sys::zx_paddr_t;

/// A window through which the controller reaches memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaWindow {
    /// The address the controller uses for `cpu_address`.
    pub device_address: u64,
    pub cpu_address: u64,
    pub size: u64,
}

/// How the controller's addresses map to physical addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DmaRanges(Vec<DmaWindow>);

/// The board driver's `fuchsia.driver.metadata.Dictionary` for the controller.
#[derive(Deserialize)]
struct DmaMetadata {
    /// `(device address, CPU address, size)` triples.
    #[serde(rename = "dma-ranges")]
    dma_ranges: Vec<i64>,
}

impl DmaRanges {
    /// Parses `(device address, CPU address, size)` triples.
    pub fn from_triples(cells: &[i64]) -> Result<Self, Status> {
        if cells.is_empty() || cells.len() % 3 != 0 {
            return Err(Status::INVALID_ARGS);
        }
        let windows = cells
            .chunks_exact(3)
            .map(|c| DmaWindow {
                device_address: c[0] as u64,
                cpu_address: c[1] as u64,
                size: c[2] as u64,
            })
            .collect();
        Ok(Self(windows))
    }

    /// The ranges the board driver gave for the controller.
    pub async fn from_pdev(pdev: &impl PlatformDevice) -> Result<Self, DriverError> {
        let metadata: DmaMetadata = pdev
            .get_deserialized_metadata()
            .await
            .inspect_err(|e| error!("Failed to get the DMA ranges: {e}"))?;
        Ok(Self::from_triples(&metadata.dma_ranges)
            .inspect_err(|_| error!("Invalid DMA ranges {:?}", metadata.dma_ranges))?)
    }

    /// The address the controller uses for the `size` bytes at physical address `paddr`, which
    /// must all be in one window (`phys_to_dma`).
    pub fn device_address(&self, paddr: u64, size: u64) -> Result<u64, Status> {
        let end = paddr.checked_add(size).ok_or(Status::OUT_OF_RANGE)?;
        self.0
            .iter()
            .find(|w| paddr >= w.cpu_address && end <= w.cpu_address + w.size)
            .map(|w| paddr - w.cpu_address + w.device_address)
            .ok_or_else(|| {
                error!("{paddr:#x}+{size:#x} is outside of the DMA ranges");
                Status::OUT_OF_RANGE
            })
    }
}

/// A part of a buffer that is contiguous in the controller's address space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub device_address: u64,
    pub length: u32,
}

/// A netdevice VMO, pinned for the controller.
pub struct PinnedVmo {
    vmo: zx::Vmo,
    pmt: Option<zx::Pmt>,
    /// The physical address of each page.
    paddrs: Vec<zx_paddr_t>,
    page_size: u64,
}

impl PinnedVmo {
    pub fn pin(bti: &zx::Bti, vmo: zx::Vmo) -> Result<Self, Status> {
        let page_size = u64::from(zx::system_get_page_size());
        let size = vmo.get_size()?.next_multiple_of(page_size);
        if size == 0 {
            return Err(Status::INVALID_ARGS);
        }
        let mut paddrs = vec![0; usize::try_from(size / page_size).map_err(|_| Status::NO_MEMORY)?];
        let pmt = bti.pin(
            zx::BtiOptions::PERM_READ | zx::BtiOptions::PERM_WRITE,
            &vmo,
            0,
            size,
            &mut paddrs,
        )?;
        Ok(Self { vmo, pmt: Some(pmt), paddrs, page_size })
    }

    /// Unpins the VMO.
    ///
    /// # Safety
    ///
    /// The controller must not access the VMO any more.
    pub unsafe fn unpin(mut self) {
        if let Some(pmt) = self.pmt.take() {
            // SAFETY: The caller guarantees the controller is done with the VMO.
            if let Err(e) = unsafe { pmt.unpin() } {
                error!("Failed to unpin a VMO: {e}");
            }
        }
    }

    /// The parts of the `length` bytes at `offset` in the controller's address space, merging
    /// physically contiguous pages, or `None` if there are more than `N`.
    pub fn segments<const N: usize>(
        &self,
        offset: u64,
        length: u32,
        ranges: &DmaRanges,
    ) -> Result<Option<arrayvec::ArrayVec<Segment, N>>, Status> {
        let end = offset.checked_add(length.into()).ok_or(Status::OUT_OF_RANGE)?;
        if length == 0 || end > self.page_size * self.paddrs.len() as u64 {
            return Err(Status::OUT_OF_RANGE);
        }
        let mut segments = arrayvec::ArrayVec::<(u64, u64), N>::new();
        let mut at = offset;
        while at < end {
            let page = (at / self.page_size) as usize;
            let in_page = at % self.page_size;
            let chunk = (self.page_size - in_page).min(end - at);
            let paddr = self.paddrs[page] as u64 + in_page;
            match segments.last_mut() {
                Some((start, len)) if *start + *len == paddr => *len += chunk,
                _ => {
                    if segments.try_push((paddr, chunk)).is_err() {
                        return Ok(None);
                    }
                }
            }
            at += chunk;
        }
        let segments = segments
            .into_iter()
            .map(|(paddr, len)| {
                Ok(Segment {
                    device_address: ranges.device_address(paddr, len)?,
                    // At most `length`.
                    length: len as u32,
                })
            })
            .collect::<Result<_, Status>>()?;
        Ok(Some(segments))
    }

    /// Writes the CPU's cached writes to the `length` bytes at `offset` back to memory, for the
    /// controller to read (`dma_map_single(DMA_TO_DEVICE)`).
    pub fn clean(&self, offset: u64, length: u32) -> Result<(), Status> {
        self.vmo.op_range(zx::VmoOp::CACHE_CLEAN, offset, length.into())
    }

    /// Cleans and invalidates the `length` bytes at `offset`, so the CPU reads what the controller
    /// writes (`dma_map_single(DMA_FROM_DEVICE)`). Invalidating alone would do, but userspace may
    /// only do it with debugging syscalls on.
    pub fn clean_invalidate(&self, offset: u64, length: u32) -> Result<(), Status> {
        self.vmo.op_range(zx::VmoOp::CACHE_CLEAN_INVALIDATE, offset, length.into())
    }
}

impl Drop for PinnedVmo {
    fn drop(&mut self) {
        if self.pmt.is_some() {
            // Closing the PMT without unpinning quarantines the pages, so the controller can't
            // corrupt memory that is reused.
            error!("Dropped a VMO the controller may still use, its pages are quarantined");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fake_bti::FakeBti;

    /// The windows the board driver gives for RP1 on a Raspberry Pi 5.
    fn rp1_ranges() -> DmaRanges {
        DmaRanges::from_triples(&[
            0x10_0000_0000,
            0x0,
            0x10_0000_0000,
            0xc0_4000_0000,
            0x1f_0000_0000,
            0x40_0000,
        ])
        .unwrap()
    }

    #[fuchsia::test]
    fn device_address() {
        let ranges = rp1_ranges();
        assert_eq!(ranges.device_address(0x1234_5000, 0x1000), Ok(0x10_1234_5000));
        assert_eq!(ranges.device_address(0x1f_0000_1000, 0x100), Ok(0xc0_4000_1000));
        assert_eq!(ranges.device_address(0x1f_003f_ff00, 0x200), Err(Status::OUT_OF_RANGE));
        assert_eq!(ranges.device_address(0x20_0000_0000, 1), Err(Status::OUT_OF_RANGE));
    }

    #[fuchsia::test]
    fn bad_triples() {
        assert_eq!(DmaRanges::from_triples(&[]), Err(Status::INVALID_ARGS));
        assert_eq!(DmaRanges::from_triples(&[1, 2]), Err(Status::INVALID_ARGS));
    }

    #[fuchsia::test]
    fn segments() {
        let bti = FakeBti::create().unwrap();
        // Pages 0 and 1 are contiguous, page 2 isn't.
        bti.set_paddrs(&[0x10_0000, 0x10_1000, 0x30_0000]);
        let vmo = zx::Vmo::create(0x3000).unwrap();
        let pinned = PinnedVmo::pin(&bti, vmo).unwrap();
        let ranges = rp1_ranges();

        let one = pinned.segments::<2>(0xf00, 0x200, &ranges).unwrap().unwrap();
        assert_eq!(one.as_slice(), [Segment { device_address: 0x10_0010_0f00, length: 0x200 }]);
        let two = pinned.segments::<2>(0x1f00, 0x200, &ranges).unwrap().unwrap();
        assert_eq!(
            two.as_slice(),
            [
                Segment { device_address: 0x10_0010_1f00, length: 0x100 },
                Segment { device_address: 0x10_0030_0000, length: 0x100 },
            ]
        );
        assert_eq!(pinned.segments::<1>(0x1f00, 0x200, &ranges), Ok(None));
        assert_eq!(pinned.segments::<2>(0x2f00, 0x200, &ranges), Err(Status::OUT_OF_RANGE));
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { pinned.unpin() };
    }
}

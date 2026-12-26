// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The netdevice VMOs the controller reads and writes.

use log::error;
use zx::Status;
use zx::sys::zx_paddr_t;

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
    /// The address of each page in the controller's address space.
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
    /// contiguous pages, or `None` if there are more than `N`.
    pub fn segments<const N: usize>(
        &self,
        offset: u64,
        length: u32,
    ) -> Result<Option<arrayvec::ArrayVec<Segment, N>>, Status> {
        let end = offset.checked_add(length.into()).ok_or(Status::OUT_OF_RANGE)?;
        if length == 0 || end > self.page_size * self.paddrs.len() as u64 {
            return Err(Status::OUT_OF_RANGE);
        }
        let mut segments = arrayvec::ArrayVec::<Segment, N>::new();
        let mut at = offset;
        while at < end {
            let page = (at / self.page_size) as usize;
            let in_page = at % self.page_size;
            // At most `length`.
            let chunk = (self.page_size - in_page).min(end - at) as u32;
            let device_address = self.paddrs[page] as u64 + in_page;
            match segments.last_mut() {
                Some(last) if last.device_address + u64::from(last.length) == device_address => {
                    last.length += chunk
                }
                _ => {
                    if segments.try_push(Segment { device_address, length: chunk }).is_err() {
                        return Ok(None);
                    }
                }
            }
            at += u64::from(chunk);
        }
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

    #[fuchsia::test]
    fn segments() {
        let bti = FakeBti::create().unwrap();
        // Pages 0 and 1 are contiguous, page 2 isn't.
        bti.set_paddrs(&[0x10_0010_0000, 0x10_0010_1000, 0x10_0030_0000]);
        let vmo = zx::Vmo::create(0x3000).unwrap();
        let pinned = PinnedVmo::pin(&bti, vmo).unwrap();

        let one = pinned.segments::<2>(0xf00, 0x200).unwrap().unwrap();
        assert_eq!(one.as_slice(), [Segment { device_address: 0x10_0010_0f00, length: 0x200 }]);
        let two = pinned.segments::<2>(0x1f00, 0x200).unwrap().unwrap();
        assert_eq!(
            two.as_slice(),
            [
                Segment { device_address: 0x10_0010_1f00, length: 0x100 },
                Segment { device_address: 0x10_0030_0000, length: 0x100 },
            ]
        );
        assert_eq!(pinned.segments::<1>(0x1f00, 0x200), Ok(None));
        assert_eq!(pinned.segments::<2>(0x2f00, 0x200), Err(Status::OUT_OF_RANGE));
        // SAFETY: Nothing does DMA with the fake BTI.
        unsafe { pinned.unpin() };
    }
}

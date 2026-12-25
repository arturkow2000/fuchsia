// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Which frames the controller receives, as Linux's `macb_set_rx_mode` sets it.
//!
//! The controller always receives broadcasts and frames to its own address. Multicast frames go
//! through a 64 bucket hash filter, so with [`RxFilter::Multicast`] some frames to addresses that
//! aren't in the list get through too, as in Linux: netstack drops them.

use mmio::Mmio;

use crate::registers::GemRegs;

/// Which frames the controller receives besides broadcasts and frames to its own address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RxFilter {
    /// Multicast frames to these addresses.
    Multicast(Vec<[u8; 6]>),
    /// All multicast frames.
    AllMulticast,
    /// All frames.
    All,
}

impl Default for RxFilter {
    fn default() -> Self {
        Self::Multicast(Vec::new())
    }
}

/// The hash bucket of `mac`: bit `j` is the XOR of bits `j`, `j + 6`, ..., `j + 42` of the
/// address, counting from bit 0 of its first byte (`hash_get_index`).
fn hash_index(mac: &[u8; 6]) -> u32 {
    let bit = |n: usize| u32::from(mac[n / 8] >> (n % 8)) & 1;
    (0..6).map(|j| (0..8).fold(0, |b, i| b ^ bit(i * 6 + j)) << j).fold(0, |h, b| h | b)
}

/// The hash buckets of `macs`, bit `n` for bucket `n` (`macb_sethashtable`).
fn hash_buckets(macs: &[[u8; 6]]) -> u64 {
    macs.iter().fold(0, |buckets, mac| buckets | 1 << hash_index(mac))
}

/// Programs `filter` (`macb_set_rx_mode`). Can be called while receiving.
pub fn set<M: Mmio>(regs: &mut GemRegs<M>, filter: &RxFilter) {
    let buckets = match filter {
        RxFilter::Multicast(macs) => hash_buckets(macs),
        RxFilter::AllMulticast | RxFilter::All => u64::MAX,
    };
    regs.hrb_mut().update(|r| r.set_buckets(buckets as u32));
    regs.hrt_mut().update(|r| r.set_buckets((buckets >> 32) as u32));
    regs.ncfgr_mut().update(|r| {
        r.set_caf(*filter == RxFilter::All);
        r.set_mtihen(buckets != 0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registers::CONTROLLER_SIZE;
    use mmio::region::MmioRegion;
    use mmio::vmo::{VmoMapping, VmoMemory};

    const NCFGR: usize = 0x4;
    const HRB: usize = 0x80;
    const HRT: usize = 0x84;
    const CAF: u32 = 1 << 4;
    const MTIHEN: u32 = 1 << 6;
    /// Bits of `NCFGR` that the filter must leave alone: FD, GBE and DRFCS.
    const OTHER: u32 = (1 << 1) | (1 << 10) | (1 << 17);

    const MDNS_V4: [u8; 6] = [0x01, 0x00, 0x5e, 0x00, 0x00, 0xfb];
    const MDNS_V6: [u8; 6] = [0x33, 0x33, 0x00, 0x00, 0x00, 0xfb];

    fn regs() -> GemRegs<MmioRegion<VmoMemory>> {
        let vmo = zx::Vmo::create(CONTROLLER_SIZE as u64).unwrap();
        let mut regs = GemRegs::new(
            VmoMapping::map_with_cache_policy(0, CONTROLLER_SIZE, vmo, zx::CachePolicy::Cached)
                .unwrap(),
        );
        regs.mmio.store32(NCFGR, OTHER);
        regs
    }

    #[test]
    fn hash() {
        // As Linux's hash_get_index computes them.
        assert_eq!(hash_index(&MDNS_V4), 56);
        assert_eq!(hash_index(&MDNS_V6), 50);
        assert_eq!(hash_index(&[0x33, 0x33, 0x00, 0x00, 0x00, 0x01]), 44);
        assert_eq!(hash_index(&[0x33, 0x33, 0xff, 0xd6, 0xfd, 0x68]), 7);
        assert_eq!(hash_index(&[0; 6]), 0);
        assert_eq!(hash_index(&[0xff; 6]), 0);
        assert_eq!(hash_index(&[0x01, 0, 0, 0, 0, 0]), 1);
        assert_eq!(hash_index(&[0, 0, 0, 0, 0, 0x80]), 32);
    }

    #[test]
    fn multicast() {
        let mut regs = regs();
        set(&mut regs, &RxFilter::Multicast(vec![MDNS_V4, MDNS_V6]));
        assert_eq!(regs.mmio.load32(HRB), 0);
        assert_eq!(regs.mmio.load32(HRT), (1 << (56 - 32)) | (1 << (50 - 32)));
        assert_eq!(regs.mmio.load32(NCFGR), OTHER | MTIHEN);
    }

    #[test]
    fn no_multicast() {
        let mut regs = regs();
        set(&mut regs, &RxFilter::All);
        set(&mut regs, &RxFilter::default());
        assert_eq!(regs.mmio.load32(HRB), 0);
        assert_eq!(regs.mmio.load32(HRT), 0);
        assert_eq!(regs.mmio.load32(NCFGR), OTHER);
    }

    #[test]
    fn all_multicast() {
        let mut regs = regs();
        set(&mut regs, &RxFilter::AllMulticast);
        assert_eq!(regs.mmio.load32(HRB), u32::MAX);
        assert_eq!(regs.mmio.load32(HRT), u32::MAX);
        assert_eq!(regs.mmio.load32(NCFGR), OTHER | MTIHEN);
    }

    #[test]
    fn promiscuous() {
        let mut regs = regs();
        set(&mut regs, &RxFilter::All);
        assert_eq!(regs.mmio.load32(HRB), u32::MAX);
        assert_eq!(regs.mmio.load32(HRT), u32::MAX);
        assert_eq!(regs.mmio.load32(NCFGR), OTHER | CAF | MTIHEN);
    }
}

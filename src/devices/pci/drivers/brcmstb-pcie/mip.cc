// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/pci/drivers/brcmstb-pcie/mip.h"

#include <zircon/assert.h>

#include <algorithm>
#include <bit>
#include <utility>

#include "src/devices/pci/drivers/brcmstb-pcie/registers.h"

namespace brcmstb_pcie {

namespace {

// The value of a MIP register for all its MSIs.
constexpr uint32_t kAllMsis = 0xffff'ffff;

}  // namespace

Mip::Mip(fdf::MmioBuffer mmio, std::vector<zx::interrupt> interrupts, uint64_t address,
         uint32_t offset)
    : mmio_(std::move(mmio)),
      interrupts_(std::move(interrupts)),
      address_(address),
      offset_(offset),
      reserved_(interrupts_.size(), false) {
  ZX_ASSERT(interrupts_.size() <= kMipMsiCount);
}

void Mip::Init() {
  // As `mip_init_domains`.
  for (uint32_t index = 0; index < kMipMsiCount / kMipMsisPerRegister; index++) {
    MipHostMask::Get(index).FromValue(0).set_msis(0).WriteTo(&mmio_);
    MipVpuMask::Get(index).FromValue(0).set_msis(kAllMsis).WriteTo(&mmio_);
    MipHostEdge::Get(index).FromValue(0).set_msis(kAllMsis).WriteTo(&mmio_);
  }
}

zx::result<uint32_t> Mip::Allocate(uint32_t count) {
  if (count == 0 || !std::has_single_bit(count)) {
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  for (uint32_t first = 0; first < reserved_.size() && reserved_.size() - first >= count; first++) {
    if (data(first) % count != 0) {
      continue;
    }
    auto begin = reserved_.begin() + first;
    if (std::none_of(begin, begin + count, [](bool reserved) { return reserved; })) {
      std::fill(begin, begin + count, true);
      return zx::ok(first);
    }
  }
  return zx::error(ZX_ERR_NO_RESOURCES);
}

void Mip::Free(uint32_t first, uint32_t count) {
  ZX_ASSERT(first <= reserved_.size() && count <= reserved_.size() - first);
  std::fill(reserved_.begin() + first, reserved_.begin() + first + count, false);
}

zx::result<zx::interrupt> Mip::GetInterrupt(uint32_t msi) const {
  if (msi >= interrupts_.size()) {
    return zx::error(ZX_ERR_OUT_OF_RANGE);
  }
  zx::interrupt interrupt;
  if (zx_status_t status = interrupts_[msi].duplicate(ZX_RIGHT_SAME_RIGHTS, &interrupt);
      status != ZX_OK) {
    return zx::error(status);
  }
  return zx::ok(std::move(interrupt));
}

}  // namespace brcmstb_pcie

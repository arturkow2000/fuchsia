// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_MIP_H_
#define SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_MIP_H_

#include <lib/driver/mmio/cpp/mmio.h>
#include <lib/zx/interrupt.h>
#include <lib/zx/result.h>

#include <cstdint>
#include <vector>

namespace brcmstb_pcie {

// The MSI controller of a root complex of the BCM2712 (brcm,bcm2712-mip), run as Linux's
// `irq-bcm2712-mip.c` does.
//
// A device raises MSI n by writing `data(n)` to `address()`, a PCI address that an inbound window
// of the root complex maps to the MIP. The MIP then raises the GIC interrupt of MSI n, an edge.
class Mip {
 public:
  // `mmio` are the registers of the MIP, `interrupts` the GIC interrupts of its MSIs (at most
  // `kMipMsiCount`), `address` the PCI address of its MSIs, and `offset` the data of the first one.
  Mip(fdf::MmioBuffer mmio, std::vector<zx::interrupt> interrupts, uint64_t address,
      uint32_t offset);

  // Unmasks the MSIs for the host, masks them for the VPU, and makes them edges.
  void Init();

  // Reserves `count` consecutive MSIs, a power of two, and returns the first one. Their data are
  // aligned to `count`, as a device with an MSI capability puts the number of the message in the
  // low bits of the data.
  zx::result<uint32_t> Allocate(uint32_t count);
  // Releases the MSIs that `Allocate` reserved.
  void Free(uint32_t first, uint32_t count);

  // Returns the interrupt of MSI `msi`.
  zx::result<zx::interrupt> GetInterrupt(uint32_t msi) const;

  uint64_t address() const { return address_; }
  uint32_t data(uint32_t msi) const { return offset_ + msi; }
  uint32_t count() const { return static_cast<uint32_t>(interrupts_.size()); }

 private:
  fdf::MmioBuffer mmio_;
  std::vector<zx::interrupt> interrupts_;
  uint64_t address_;
  uint32_t offset_;
  // Whether each MSI is reserved.
  std::vector<bool> reserved_;
};

}  // namespace brcmstb_pcie

#endif  // SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_MIP_H_

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_

#include <lib/driver/devicetree/manager/visitor.h>

namespace rpi5_dt {

// Gives the brcmstb-pcie driver what it needs about a BCM2712 PCIe root complex
// (brcm,bcm2712-pcie):
// - `fuchsia.driver.metadata.Dictionary` metadata with `ranges` and `dma-ranges` (groups of the
//   PCI address space, the PCI address, the CPU address and the size, with the CPU addresses
//   translated to the root bus) and `max-link-speed`.
// - A BTI for the devices behind it.
//
// Its resets come from the reset visitor (`resets` and `reset-names`), its interrupts from the GIC
// visitor.
class BrcmstbPcieVisitor : public fdf_devicetree::Visitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_

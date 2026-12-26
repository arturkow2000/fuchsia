// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_

#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/devicetree/manager/visitor.h>

#include <cstdint>
#include <map>
#include <optional>
#include <vector>

namespace rpi5_dt {

// Gives the brcmstb-pcie driver what it needs about a BCM2712 PCIe root complex
// (brcm,bcm2712-pcie):
// - `fuchsia.driver.metadata.Dictionary` metadata with `ranges` and `dma-ranges` (groups of the
//   PCI address space, the PCI address, the CPU address and the size, with the CPU addresses
//   translated to the root bus) and `max-link-speed`.
// - A BTI for the devices behind it, of a stub IOMMU with the inbound window (`dma-ranges`) that
//   RAM is in, so that pinning memory gives the PCI addresses that the devices see it at.
// - If its `msi-parent` is a MIP (brcm,bcm2712-mip), the MIP, which the driver runs as its MSI
//   controller: the MIP's platform device, with its registers (MMIO 0, from the MMIO visitor), as
//   the "mip" composite parent, and in the metadata the PCI address that the devices write their
//   MSIs to (`msi-address`), the data of the first MSI (`msi-offset`, from `brcm,msi-offset`), the
//   number of MSIs (`msi-count`) and the GIC interrupt of the first MSI (`msi-interrupt`, from
//   `msi-ranges`; MSI n raises interrupt `msi-interrupt` + n, a rising edge).
//
// The driver creates the MSIs' interrupts itself, from the IRQ resource: as the platform device
// gets a node property for each interrupt, it can't have the 64 of a MIP.
//
// Its resets come from the reset visitor (`resets` and `reset-names`), its interrupts from the GIC
// visitor.
//
// The root complex gets its MIP and its metadata when it is finalized, as the MIP may be visited
// after it.
class BrcmstbPcieVisitor : public fdf_devicetree::Visitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
  zx::result<> FinalizeNode(fdf_devicetree::Node& node) override;

 private:
  // A MIP, as the root complex that it's the `msi-parent` of gets it.
  struct Mip {
    // The ID of the MIP's node, the instance ID of its platform device.
    uint32_t node_id;
    // The PCI address that the devices write their MSIs to.
    uint64_t address;
    // The data of the first MSI.
    uint32_t offset;
    // The number of MSIs.
    uint32_t count;
    // The GIC interrupt of the first MSI.
    uint32_t interrupt;
  };

  // A root complex, waiting to be finalized.
  struct RootComplex {
    std::vector<fuchsia_driver_metadata::DictionaryEntry> entries;
    std::optional<fdf_devicetree::Phandle> msi_parent;
  };

  // The MIPs, by phandle.
  std::map<fdf_devicetree::Phandle, Mip> mips_;
  // The root complexes, by node ID.
  std::map<uint32_t, RootComplex> root_complexes_;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_PCIE_VISITOR_H_

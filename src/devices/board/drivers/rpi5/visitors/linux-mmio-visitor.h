// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_MMIO_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_MMIO_VISITOR_H_

#include <lib/driver/devicetree/visitors/default/mmio/mmio.h>

namespace rpi5_dt {

// The SDK's MMIO visitor, for the nodes whose `reg` entries all are CPU addresses.
//
// Some Linux bindings put other addresses in `reg`: the second entry of the BCM2712's MSI
// controllers (brcm,bcm2712-mip) is the PCIe address of their doorbell, which no bus `ranges`
// covers. The SDK's visitor publishes such an entry with a length but no base, which the platform
// bus rejects along with the whole node. For those nodes, only the entries that are CPU addresses
// are added (and `memory-region` isn't handled). A node whose `reg` doesn't match the cells of its
// parent gets no registers.
class LinuxMmioVisitor : public fdf_devicetree::MmioVisitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_MMIO_VISITOR_H_

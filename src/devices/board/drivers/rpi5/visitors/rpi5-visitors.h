// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RPI5_VISITORS_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RPI5_VISITORS_H_

#include <lib/driver/devicetree/manager/visitor.h>
#include <lib/driver/devicetree/visitors/default/bind-property/bind-property.h>
#include <lib/driver/devicetree/visitors/default/boot-metadata/boot-metadata.h>
#include <lib/driver/devicetree/visitors/default/driver-host/driver-host.h>
#include <lib/driver/devicetree/visitors/default/fuchsia-config/fuchsia-config.h>
#include <lib/driver/devicetree/visitors/default/smc/smc.h>
#include <lib/driver/devicetree/visitors/drivers/reset/reset-visitor.h>
#include <lib/driver/devicetree/visitors/multivisitor.h>

#include <set>
#include <string>

#include "src/devices/board/drivers/rpi5/visitors/brcmstb-gpio-visitor.h"
#include "src/devices/board/drivers/rpi5/visitors/brcmstb-pcie-visitor.h"
#include "src/devices/board/drivers/rpi5/visitors/gic-interrupt-visitor.h"
#include "src/devices/board/drivers/rpi5/visitors/linux-mmio-visitor.h"
#include "src/devices/board/drivers/rpi5/visitors/rp1-visitor.h"

namespace rpi5_dt {

// The visitors of the Raspberry Pi 5 board driver, for the devicetree that the firmware passes,
// which follows the Linux bindings.
//
// The SDK's visitors are written for the Fuchsia bindings and fail on many nodes of that
// devicetree (which aborts the whole walk), so only some are used, and only on the nodes that the
// board publishes: the enabled ones, outside of the PCI host bridges. The rest is skipped:
// - Disabled nodes, and their children, aren't published, and are what config.txt overlays turn
//   on. Nodes that reference them still find them.
// - The nodes below a PCI host bridge (RP1 and its peripherals) have PCI addresses, and are
//   reached through the PCI bus driver rather than the platform bus. Only `Rp1Visitor` visits
//   them: it publishes the `rp1` node, with the metadata of RP1's peripherals, for the rp1 driver.
// - Of the nodes that have the same name (such as the `l2-cache` of each CPU), only the first one
//   is published, as the names of a node's children must be unique.
// - The BTI visitor is left out: the BCM2712 IOMMUs have `#iommu-cells = <0>`, and no driver of
//   their users exists yet.
// - The interrupts are added by `GicInterruptVisitor` rather than the SDK's arm-gic visitor.
class Rpi5Visitors : public fdf_devicetree::Visitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
  zx::result<> FinalizeNode(fdf_devicetree::Node& node) override;

 private:
  fdf_devicetree::MultiVisitor<fdf_devicetree::BindPropertyVisitor, LinuxMmioVisitor,
                               fdf_devicetree::BootMetadataVisitor, fdf_devicetree::SmcVisitor,
                               fdf_devicetree::DriverHostVisitor,
                               fdf_devicetree::FuchsiaConfigVisitor, GicInterruptVisitor,
                               reset_dt::ResetVisitor, BrcmstbGpioVisitor, BrcmstbPcieVisitor>
      visitors_;
  Rp1Visitor rp1_visitor_;
  // The names of the nodes that are visited, which are published under them.
  std::set<std::string> names_;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RPI5_VISITORS_H_

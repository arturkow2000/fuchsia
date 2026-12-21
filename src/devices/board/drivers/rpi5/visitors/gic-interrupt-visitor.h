// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_GIC_INTERRUPT_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_GIC_INTERRUPT_VISITOR_H_

#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/devicetree/manager/visitor.h>

#include <cstdint>
#include <optional>
#include <vector>

namespace rpi5_dt {

// Returns whether `node` is a GIC.
bool IsGic(fdf_devicetree::Node& node);

// Returns the interrupt of the GIC interrupt specifier `cells` (its type, number and flags), or
// nullopt if it isn't an SPI or PPI with a trigger the GIC detects.
std::optional<fuchsia_hardware_platform_bus::Irq> DecodeGicInterrupt(
    const std::vector<uint32_t>& cells);

// Adds the interrupts of a node that go to the GIC as its platform device's interrupts, from
// `interrupts` (with the `interrupt-parent` that Linux finds) or `interrupts-extended`, named after
// `interrupt-names`.
//
// The interrupts that go to another interrupt controller (such as the BCM2712's second-level
// controllers) are left out, as are those that can't be decoded: a warning is logged rather than
// an error returned, which would stop the walk of the whole devicetree.
//
// The SDK's arm-gic visitor isn't used, as its interrupt parser looks up `interrupt-parent` from
// the parent of a node rather than the node itself.
class GicInterruptVisitor : public fdf_devicetree::Visitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_GIC_INTERRUPT_VISITOR_H_

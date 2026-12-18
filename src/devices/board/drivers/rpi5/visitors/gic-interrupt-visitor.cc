// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/gic-interrupt-visitor.h"

#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/logging/cpp/logger.h>

#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

namespace fpbus = fuchsia_hardware_platform_bus;

constexpr std::array<std::string_view, 5> kGicCompatibles = {
    "arm,gic-400", "arm,cortex-a15-gic", "arm,cortex-a9-gic", "arm,cortex-a7-gic", "arm,gic-v3",
};

// The interrupt types of the first cell (dt-bindings/interrupt-controller/arm-gic.h).
constexpr uint32_t kGicSpi = 0;
constexpr uint32_t kGicPpi = 1;

// The INTIDs of the first SPI and the first PPI.
constexpr uint32_t kFirstSpi = 32;
constexpr uint32_t kFirstPpi = 16;

// The trigger types in bits 3:0 of the third cell (dt-bindings/interrupt-controller/irq.h).
constexpr uint32_t kTriggerMask = 0xf;
constexpr uint32_t kEdgeRising = 1;
constexpr uint32_t kEdgeFalling = 2;
constexpr uint32_t kLevelHigh = 4;
constexpr uint32_t kLevelLow = 8;

bool IsGic(fdf_devicetree::Node& node) {
  for (std::string_view compatible : kGicCompatibles) {
    if (IsCompatible(node, compatible)) {
      return true;
    }
  }
  return false;
}

// An interrupt specifier, and the interrupt controller that it is for.
struct Specifier {
  fdf_devicetree::Node* controller;
  std::vector<uint32_t> cells;
};

// Returns the number of cells of the specifiers of `controller`, if it has a valid one.
std::optional<uint32_t> InterruptCells(fdf_devicetree::Node& controller) {
  zx::result cells = controller.GetProperty<uint32_t>("#interrupt-cells");
  if (cells.is_error() || *cells == 0) {
    return std::nullopt;
  }
  return *cells;
}

// Returns the specifiers of `interrupts` and their controller, the interrupt parent of `node`.
std::optional<std::vector<Specifier>> Interrupts(fdf_devicetree::Node& node,
                                                 const std::vector<uint32_t>& cells) {
  fdf_devicetree::Node* controller = InterruptParent(node);
  if (controller == nullptr) {
    fdf::warn("Node '{}' has interrupts but no interrupt parent", node.name());
    return std::nullopt;
  }
  std::optional count = InterruptCells(*controller);
  if (!count || cells.size() % *count != 0) {
    fdf::warn("Node '{}' has interrupts that don't match the #interrupt-cells of '{}'", node.name(),
              controller->name());
    return std::nullopt;
  }
  std::vector<Specifier> specifiers;
  for (size_t i = 0; i < cells.size(); i += *count) {
    specifiers.push_back({controller, {cells.begin() + i, cells.begin() + i + *count}});
  }
  return specifiers;
}

// Returns the specifiers of `interrupts-extended`, each preceded by the phandle of its controller.
std::optional<std::vector<Specifier>> InterruptsExtended(fdf_devicetree::Node& node,
                                                         const std::vector<uint32_t>& cells) {
  std::vector<Specifier> specifiers;
  for (size_t i = 0; i < cells.size();) {
    zx::result reference = node.GetReferenceNode(cells[i]);
    std::optional count = reference.is_ok() ? InterruptCells(*reference->GetNode()) : std::nullopt;
    if (!count || cells.size() - i - 1 < *count) {
      fdf::warn("Node '{}' has invalid interrupts-extended", node.name());
      return std::nullopt;
    }
    specifiers.push_back(
        {reference->GetNode(), {cells.begin() + i + 1, cells.begin() + i + 1 + *count}});
    i += 1 + *count;
  }
  return specifiers;
}

// Returns the interrupt of a GIC specifier: its type, number and flags.
std::optional<fpbus::Irq> Decode(const std::vector<uint32_t>& cells) {
  if (cells.size() < 3) {
    return std::nullopt;
  }
  const uint32_t type = cells[0];
  const uint32_t number = cells[1];
  const uint32_t trigger = cells[2] & kTriggerMask;
  uint32_t intid;
  if (type == kGicSpi) {
    intid = kFirstSpi + number;
  } else if (type == kGicPpi && number < kFirstSpi - kFirstPpi) {
    intid = kFirstPpi + number;
  } else {
    return std::nullopt;
  }
  // The GIC only detects rising edges and high levels on SPIs.
  fpbus::ZirconInterruptMode mode;
  switch (trigger) {
    case kEdgeRising:
      mode = fpbus::ZirconInterruptMode::kEdgeHigh;
      break;
    case kLevelHigh:
      mode = fpbus::ZirconInterruptMode::kLevelHigh;
      break;
    case kEdgeFalling:
      if (type == kGicSpi) {
        return std::nullopt;
      }
      mode = fpbus::ZirconInterruptMode::kEdgeLow;
      break;
    case kLevelLow:
      if (type == kGicSpi) {
        return std::nullopt;
      }
      mode = fpbus::ZirconInterruptMode::kLevelLow;
      break;
    default:
      return std::nullopt;
  }
  fpbus::Irq irq;
  irq.irq() = fpbus::IrqSpec::WithIrq(intid);
  irq.mode() = mode;
  return irq;
}

}  // namespace

zx::result<> GicInterruptVisitor::Visit(fdf_devicetree::Node& node,
                                        const devicetree::PropertyDecoder& decoder) {
  const auto& properties = node.properties();
  std::optional<std::vector<Specifier>> specifiers;
  if (auto extended = properties.find("interrupts-extended"); extended != properties.end()) {
    specifiers = InterruptsExtended(node, Cells(extended->second.AsBytes()));
  } else if (auto interrupts = properties.find("interrupts"); interrupts != properties.end()) {
    specifiers = Interrupts(node, Cells(interrupts->second.AsBytes()));
  } else {
    return zx::ok();
  }
  if (!specifiers) {
    return zx::ok();
  }

  zx::result names = node.GetProperty<std::vector<std::string>>("interrupt-names");
  const bool named = names.is_ok() && names->size() == specifiers->size();
  if (names.is_ok() && !named) {
    fdf::warn("Node '{}' has {} interrupt-names for {} interrupts, leaving them unnamed",
              node.name(), names->size(), specifiers->size());
  }

  for (size_t i = 0; i < specifiers->size(); i++) {
    const Specifier& specifier = (*specifiers)[i];
    if (!IsGic(*specifier.controller)) {
      continue;
    }
    std::optional irq = Decode(specifier.cells);
    if (!irq) {
      fdf::warn("Node '{}' has an unsupported GIC interrupt (index {})", node.name(), i);
      continue;
    }
    if (named) {
      irq->name() = (*names)[i];
    }
    node.AddIrq(*irq);
  }
  return zx::ok();
}

}  // namespace rpi5_dt

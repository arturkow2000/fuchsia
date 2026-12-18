// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

#include <algorithm>
#include <string>

namespace rpi5_dt {

namespace {

fdf_devicetree::Node* Parent(fdf_devicetree::Node& node) { return node.parent().GetNode(); }

}  // namespace

bool IsEnabled(fdf_devicetree::Node& node) {
  for (fdf_devicetree::Node* current = &node; current != nullptr; current = Parent(*current)) {
    zx::result status = current->GetProperty<std::string>("status");
    if (status.is_ok() && *status != "okay" && *status != "ok") {
      return false;
    }
  }
  return true;
}

bool IsBehindPciHost(fdf_devicetree::Node& node) {
  for (fdf_devicetree::Node* current = Parent(node); current != nullptr;
       current = Parent(*current)) {
    zx::result device_type = current->GetProperty<std::string>("device_type");
    if (device_type.is_ok() && *device_type == "pci") {
      return true;
    }
  }
  return false;
}

bool IsCompatible(fdf_devicetree::Node& node, std::string_view compatible) {
  zx::result compatibles = node.GetProperty<std::vector<std::string>>("compatible");
  return compatibles.is_ok() && std::ranges::find(*compatibles, compatible) != compatibles->end();
}

fdf_devicetree::Node* InterruptParent(fdf_devicetree::Node& node) {
  fdf_devicetree::Node* child = &node;
  while (true) {
    fdf_devicetree::Node* parent = nullptr;
    if (zx::result phandle = child->GetProperty<uint32_t>("interrupt-parent"); phandle.is_ok()) {
      zx::result reference = child->GetReferenceNode(*phandle);
      if (reference.is_error()) {
        return nullptr;
      }
      parent = reference->GetNode();
    } else {
      parent = Parent(*child);
    }
    if (parent == nullptr || parent->GetProperty<uint32_t>("#interrupt-cells").is_ok()) {
      return parent;
    }
    child = parent;
  }
}

std::vector<uint32_t> Cells(devicetree::ByteView bytes) {
  std::vector<uint32_t> cells(bytes.size() / sizeof(uint32_t));
  for (size_t i = 0; i < cells.size(); i++) {
    const uint8_t* cell = &bytes[i * sizeof(uint32_t)];
    cells[i] = (uint32_t{cell[0]} << 24) | (uint32_t{cell[1]} << 16) | (uint32_t{cell[2]} << 8) |
               uint32_t{cell[3]};
  }
  return cells;
}

std::optional<uint64_t> ReadCells(const std::vector<uint32_t>& cells, size_t index, size_t count) {
  if (count > 2 || index + count > cells.size()) {
    return std::nullopt;
  }
  uint64_t value = 0;
  for (size_t i = 0; i < count; i++) {
    value = (value << 32) | cells[index + i];
  }
  return value;
}

std::optional<uint64_t> TranslateDmaAddress(const devicetree::PropertyDecoder& decoder,
                                            uint64_t address) {
  for (const devicetree::PropertyDecoder* bus = decoder.parent(); bus && bus->parent();
       bus = bus->parent()) {
    std::optional dma_ranges = bus->FindProperty("dma-ranges");
    if (!dma_ranges) {
      continue;
    }
    std::optional ranges = dma_ranges->AsRanges(*bus);
    if (!ranges) {
      return std::nullopt;
    }
    std::optional translated = ranges->TranslateChildAddress(address);
    if (!translated) {
      return std::nullopt;
    }
    address = *translated;
  }
  return address;
}

}  // namespace rpi5_dt

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/brcmstb-pcie-visitor.h"

#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/logging/cpp/logger.h>

#include <functional>
#include <optional>
#include <string_view>
#include <vector>

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

namespace fpbus = fuchsia_hardware_platform_bus;
namespace fmetadata = fuchsia_driver_metadata;

constexpr char kPcieCompatible[] = "brcm,bcm2712-pcie";
constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";
// The cells of a PCI address: phys.hi (the space code and flags), then the 64-bit address.
constexpr uint32_t kPciAddressCells = 3;
// The IOMMU of the BTI of the devices behind the root complex. There is none: the platform bus
// then gives a BTI of the dummy IOMMU.
constexpr uint32_t kIommuId = 0;

using Translate = std::function<std::optional<uint64_t>(uint64_t)>;

// Returns the windows of the `ranges`-like property `name` as groups of 4: phys.hi, the PCI
// address, the CPU address (the parent address translated with `translate`) and the size.
std::optional<std::vector<int64_t>> Windows(const devicetree::PropertyDecoder& decoder,
                                            std::string_view node_name, std::string_view name,
                                            const Translate& translate) {
  std::optional property = decoder.FindProperty(name);
  std::optional address_cells = decoder.num_address_cells();
  std::optional size_cells = decoder.num_size_cells();
  std::optional parent_address_cells =
      decoder.parent() ? decoder.parent()->num_address_cells() : std::nullopt;
  if (!property || address_cells != kPciAddressCells || !size_cells || !parent_address_cells) {
    fdf::warn("PCIe root complex '{}' has no valid {}", node_name, name);
    return std::nullopt;
  }

  const std::vector<uint32_t> cells = Cells(property->AsBytes());
  const size_t entry_cells = kPciAddressCells + *parent_address_cells + *size_cells;
  if (cells.empty() || cells.size() % entry_cells != 0) {
    fdf::warn("PCIe root complex '{}' has {} cells in {}, not groups of {}", node_name,
              cells.size(), name, entry_cells);
    return std::nullopt;
  }

  std::vector<int64_t> windows;
  for (size_t i = 0; i < cells.size(); i += entry_cells) {
    std::optional pci = ReadCells(cells, i + 1, kPciAddressCells - 1);
    std::optional parent = ReadCells(cells, i + kPciAddressCells, *parent_address_cells);
    std::optional size =
        ReadCells(cells, i + kPciAddressCells + *parent_address_cells, *size_cells);
    std::optional cpu = parent ? translate(*parent) : std::nullopt;
    if (!pci || !cpu || !size) {
      fdf::warn("PCIe root complex '{}' has an invalid window in {}", node_name, name);
      return std::nullopt;
    }
    windows.insert(windows.end(), {static_cast<int64_t>(cells[i]), static_cast<int64_t>(*pci),
                                   static_cast<int64_t>(*cpu), static_cast<int64_t>(*size)});
  }
  return windows;
}

}  // namespace

zx::result<> BrcmstbPcieVisitor::Visit(fdf_devicetree::Node& node,
                                       const devicetree::PropertyDecoder& decoder) {
  if (!IsCompatible(node, kPcieCompatible)) {
    return zx::ok();
  }

  std::optional ranges = Windows(decoder, node.name(), "ranges", [&](uint64_t address) {
    return decoder.TranslateAddress(address);
  });
  std::optional dma_ranges = Windows(decoder, node.name(), "dma-ranges", [&](uint64_t address) {
    return TranslateDmaAddress(decoder, address);
  });
  if (!ranges || !dma_ranges) {
    // The driver can't run without them, and fails to start.
    return zx::ok();
  }

  fmetadata::Dictionary dictionary;
  std::vector<fmetadata::DictionaryEntry>& entries = dictionary.entries().emplace();
  entries.emplace_back("ranges", fmetadata::DictionaryValue::WithInt64Vec(std::move(*ranges)));
  entries.emplace_back("dma-ranges",
                       fmetadata::DictionaryValue::WithInt64Vec(std::move(*dma_ranges)));
  if (zx::result speed = node.GetProperty<uint32_t>("max-link-speed"); speed.is_ok()) {
    entries.emplace_back("max-link-speed", fmetadata::DictionaryValue::WithInt64(*speed));
  }
  fit::result persisted = fidl::Persist(dictionary);
  if (persisted.is_error()) {
    fdf::error("Failed to persist the metadata of '{}': {}", node.name(),
               persisted.error_value().FormatDescription());
    return zx::error(persisted.error_value().status());
  }
  node.AddMetadata(
      fpbus::Metadata{{.id = kDictionaryMetadataId, .data = std::move(persisted.value())}});
  node.AddBti(fpbus::Bti{{.iommu_id = kIommuId, .bti_id = node.id()}});
  return zx::ok();
}

}  // namespace rpi5_dt

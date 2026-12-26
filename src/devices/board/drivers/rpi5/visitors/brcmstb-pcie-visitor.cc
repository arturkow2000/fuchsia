// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/brcmstb-pcie-visitor.h"

#include <lib/driver/component/cpp/composite_node_spec.h>
#include <lib/driver/component/cpp/node_properties.h>
#include <lib/driver/logging/cpp/logger.h>

#include <functional>
#include <optional>
#include <string_view>
#include <utility>
#include <vector>

#include <bind/fuchsia/cpp/bind.h>
#include <bind/fuchsia/platform/cpp/bind.h>

#include "src/devices/board/drivers/rpi5/visitors/gic-interrupt-visitor.h"
#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

namespace fpbus = fuchsia_hardware_platform_bus;
namespace fmetadata = fuchsia_driver_metadata;

constexpr char kPcieCompatible[] = "brcm,bcm2712-pcie";
constexpr char kMipCompatible[] = "brcm,bcm2712-mip";
constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";
// The cells of a PCI address: phys.hi (the space code and flags), then the 64-bit address.
constexpr uint32_t kPciAddressCells = 3;
// The values that `Windows` returns for each window.
constexpr size_t kWindowValues = 4;
// The physical address of the start of RAM on the BCM2712.
constexpr int64_t kRamBase = 0;
// The number of MSIs of a MIP: its registers have a bit for each of 64 MSIs.
constexpr uint32_t kMipMsiCount = 64;
// The cell of the interrupt number in a GIC interrupt specifier.
constexpr size_t kGicNumberCell = 1;
// The name of the MIP's composite parent, and the service of a platform device.
constexpr char kMipParentName[] = "mip";
constexpr char kPlatformDeviceService[] = "fuchsia.hardware.platform.device.Service";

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

// Returns the inbound window that RAM is in, from the `dma-ranges` that `Windows` returned.
std::optional<fpbus::StubWindow> RamWindow(const std::vector<int64_t>& dma_ranges) {
  for (size_t i = 0; i < dma_ranges.size(); i += kWindowValues) {
    if (dma_ranges[i + 2] == kRamBase) {
      return fpbus::StubWindow{{
          .cpu_base = static_cast<uint64_t>(dma_ranges[i + 2]),
          .bus_base = static_cast<uint64_t>(dma_ranges[i + 1]),
          .size = static_cast<uint64_t>(dma_ranges[i + 3]),
      }};
    }
  }
  return std::nullopt;
}

// The GIC interrupts of the MSIs of a MIP: MSI n is interrupt `first` + n.
struct MipInterrupts {
  uint32_t first;
  uint32_t count;
};

// Returns the GIC interrupts of the MSIs of the MIP `node`, from its `msi-ranges` (the GIC, the
// specifier of its first interrupt, and the number of interrupts) and its `brcm,msi-offset`, as
// Linux's irq-bcm2712-mip.c reads them: MSI n is the interrupt `msi-offset` + n after the first.
std::optional<MipInterrupts> GetMipInterrupts(fdf_devicetree::Node& node, uint32_t offset) {
  const auto& properties = node.properties();
  auto ranges = properties.find("msi-ranges");
  if (ranges == properties.end()) {
    fdf::warn("MIP '{}' has no msi-ranges", node.name());
    return std::nullopt;
  }
  const std::vector<uint32_t> cells = Cells(ranges->second.AsBytes());
  zx::result gic = cells.empty() ? zx::error(ZX_ERR_NOT_FOUND) : node.GetReferenceNode(cells[0]);
  if (gic.is_error() || !IsGic(*gic->GetNode())) {
    fdf::warn("MIP '{}' has msi-ranges that aren't GIC interrupts", node.name());
    return std::nullopt;
  }
  zx::result specifier_cells = gic->GetNode()->GetProperty<uint32_t>("#interrupt-cells");
  // The phandle, the specifier and the count.
  if (specifier_cells.is_error() || *specifier_cells <= kGicNumberCell ||
      cells.size() != *specifier_cells + 2) {
    fdf::warn("MIP '{}' has invalid msi-ranges", node.name());
    return std::nullopt;
  }
  const uint32_t count = cells.back();
  if (count == 0 || offset > kMipMsiCount || count > kMipMsiCount - offset) {
    fdf::warn("MIP '{}' has {} MSIs from {}, beyond its {}", node.name(), count, offset,
              kMipMsiCount);
    return std::nullopt;
  }

  // The driver makes them edges, as the MIP raises them.
  std::vector<uint32_t> specifier(cells.begin() + 1, cells.end() - 1);
  specifier[kGicNumberCell] += offset;
  std::optional irq = DecodeGicInterrupt(specifier);
  if (!irq || irq->mode() != fpbus::ZirconInterruptMode::kEdgeHigh ||
      irq->irq()->Which() != fpbus::IrqSpec::Tag::kIrq) {
    fdf::warn("MIP '{}' has msi-ranges that aren't rising edges of GIC SPIs", node.name());
    return std::nullopt;
  }
  return MipInterrupts{.first = irq->irq()->irq().value(), .count = count};
}

// Returns the composite parent of the platform device of the MIP with node ID `mip_id`, as the
// devicetree manager makes the primary parent of a platform device.
fuchsia_driver_framework::ParentSpec2 MipParentSpec(uint32_t mip_id) {
  return fuchsia_driver_framework::ParentSpec2{{
      .bind_rules =
          {
              fdf::MakeAcceptBindRule(bind_fuchsia::PROTOCOL,
                                      bind_fuchsia_platform::BIND_PROTOCOL_DEVICE),
              fdf::MakeAcceptBindRule(bind_fuchsia::PLATFORM_DEV_VID,
                                      bind_fuchsia_platform::BIND_PLATFORM_DEV_VID_GENERIC),
              fdf::MakeAcceptBindRule(bind_fuchsia::PLATFORM_DEV_DID,
                                      bind_fuchsia_platform::BIND_PLATFORM_DEV_DID_DEVICETREE),
              fdf::MakeAcceptBindRule(bind_fuchsia::PLATFORM_DEV_INSTANCE_ID, mip_id),
          },
      .properties =
          {
              fdf::MakeProperty2(bind_fuchsia::SERVICE, kPlatformDeviceService),
              fdf::MakeProperty2(bind_fuchsia::NAME, kMipParentName),
          },
  }};
}

}  // namespace

zx::result<> BrcmstbPcieVisitor::Visit(fdf_devicetree::Node& node,
                                       const devicetree::PropertyDecoder& decoder) {
  if (IsCompatible(node, kMipCompatible)) {
    if (!node.phandle()) {
      // No root complex refers to it.
      return zx::ok();
    }
    // The registers (which the MMIO visitor adds), then the PCI address that the devices write
    // their MSIs to.
    const auto& properties = node.properties();
    auto reg_property = properties.find("reg");
    std::optional reg =
        reg_property == properties.end() ? std::nullopt : reg_property->second.AsReg(decoder);
    std::optional<uint64_t> address = reg && reg->size() >= 2 ? (*reg)[1].address() : std::nullopt;
    if (!address) {
      fdf::warn("MIP '{}' has no MSI address", node.name());
      return zx::ok();
    }
    zx::result offset = node.GetProperty<uint32_t>("brcm,msi-offset");
    std::optional interrupts = GetMipInterrupts(node, offset.value_or(0));
    if (!interrupts) {
      return zx::ok();
    }
    mips_[*node.phandle()] = Mip{
        .node_id = node.id(),
        .address = *address,
        .offset = offset.value_or(0),
        .count = interrupts->count,
        .interrupt = interrupts->first,
    };
    return zx::ok();
  }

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

  // The platform bus knows the IOMMU by the ID of the node.
  if (std::optional window = RamWindow(*dma_ranges)) {
    if (zx::result result = node.RegisterIommu(
            node.id(),
            fpbus::Iommu::WithStubWindow(fpbus::StubWindowIommu{{.windows = {*window}}}));
        result.is_error()) {
      return result.take_error();
    }
    node.AddBti(fpbus::Bti{{.iommu_id = node.id(), .bti_id = node.id()}});
  } else {
    // The driver needs a BTI, and fails to start.
    fdf::warn("PCIe root complex '{}' has no RAM in its dma-ranges", node.name());
  }

  RootComplex& root_complex = root_complexes_[node.id()];
  root_complex.entries.emplace_back("ranges",
                                    fmetadata::DictionaryValue::WithInt64Vec(std::move(*ranges)));
  root_complex.entries.emplace_back(
      "dma-ranges", fmetadata::DictionaryValue::WithInt64Vec(std::move(*dma_ranges)));
  if (zx::result speed = node.GetProperty<uint32_t>("max-link-speed"); speed.is_ok()) {
    root_complex.entries.emplace_back("max-link-speed",
                                      fmetadata::DictionaryValue::WithInt64(*speed));
  }
  if (zx::result msi_parent = node.GetProperty<uint32_t>("msi-parent"); msi_parent.is_ok()) {
    root_complex.msi_parent = *msi_parent;
  }
  return zx::ok();
}

zx::result<> BrcmstbPcieVisitor::FinalizeNode(fdf_devicetree::Node& node) {
  auto root_complex = root_complexes_.find(node.id());
  if (root_complex == root_complexes_.end()) {
    return zx::ok();
  }
  std::vector<fmetadata::DictionaryEntry>& entries = root_complex->second.entries;

  // The other root complexes of the BCM2712 have their own MSI controller as `msi-parent`, which
  // the driver doesn't support.
  const std::optional<fdf_devicetree::Phandle>& msi_parent = root_complex->second.msi_parent;
  if (auto mip = msi_parent ? mips_.find(*msi_parent) : mips_.end(); mip != mips_.end()) {
    node.AddNodeSpec(MipParentSpec(mip->second.node_id));
    entries.emplace_back("msi-address", fmetadata::DictionaryValue::WithInt64(
                                            static_cast<int64_t>(mip->second.address)));
    entries.emplace_back("msi-offset", fmetadata::DictionaryValue::WithInt64(mip->second.offset));
    entries.emplace_back("msi-count", fmetadata::DictionaryValue::WithInt64(mip->second.count));
    entries.emplace_back("msi-interrupt",
                         fmetadata::DictionaryValue::WithInt64(mip->second.interrupt));
  } else {
    fdf::warn("PCIe root complex '{}' has no MIP as msi-parent, its devices get no MSIs",
              node.name());
  }

  fmetadata::Dictionary dictionary;
  dictionary.entries() = std::move(entries);
  root_complexes_.erase(root_complex);
  fit::result persisted = fidl::Persist(dictionary);
  if (persisted.is_error()) {
    fdf::error("Failed to persist the metadata of '{}': {}", node.name(),
               persisted.error_value().FormatDescription());
    return zx::error(persisted.error_value().status());
  }
  node.AddMetadata(
      fpbus::Metadata{{.id = kDictionaryMetadataId, .data = std::move(persisted.value())}});
  return zx::ok();
}

}  // namespace rpi5_dt

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/rp1-visitor.h"

#include <fidl/fuchsia.boot.metadata/cpp/fidl.h>
#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <fidl/fuchsia.hardware.clockimpl/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/component/cpp/composite_node_spec.h>
#include <lib/driver/component/cpp/node_properties.h>
#include <lib/driver/logging/cpp/logger.h>

#include <algorithm>
#include <array>
#include <format>
#include <map>
#include <utility>

#include <bind/fuchsia/cpp/bind.h>

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

namespace fpbus = fuchsia_hardware_platform_bus;
namespace fclockimpl = fuchsia_hardware_clockimpl;
namespace fbootmetadata = fuchsia_boot_metadata;
namespace fmetadata = fuchsia_driver_metadata;

constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";
// The address space of a PCI address, in its `phys.hi` cell (IEEE 1275 PCI bus binding, `ss`).
constexpr uint32_t kPciSpaceMask = 0x0300'0000;
constexpr size_t kPciAddressCells = 3;

constexpr char kClockControllerCompatible[] = "raspberrypi,rp1-clocks";
constexpr char kPciService[] = "fuchsia.hardware.pci.Service";

// Returns whether `node` is the `rp1` node: named `rp1`, right below a PCIe root complex.
bool IsRp1(fdf_devicetree::Node& node) {
  const std::string& name = node.name();
  if (name != "rp1" && !name.starts_with("rp1@")) {
    return false;
  }
  fdf_devicetree::Node* parent = node.parent().GetNode();
  if (parent == nullptr) {
    return false;
  }
  zx::result device_type = parent->GetProperty<std::string>("device_type");
  return device_type.is_ok() && *device_type == "pci";
}

// Returns whether `node` is below the node with ID `ancestor`.
bool IsBelow(fdf_devicetree::Node& node, uint32_t ancestor) {
  for (fdf_devicetree::Node* current = node.parent().GetNode(); current != nullptr;
       current = current->parent().GetNode()) {
    if (current->id() == ancestor) {
      return true;
    }
  }
  return false;
}

// Returns the value of the `count` least significant cells of the `total` cells at `index`: the
// address in a PCI address (whose first cell is `phys.hi`), the whole value otherwise.
std::optional<uint64_t> ReadAddress(const std::vector<uint32_t>& cells, size_t index,
                                    size_t total) {
  const size_t count = std::min<size_t>(total, 2);
  return ReadCells(cells, index + total - count, count);
}

// Returns the MAC address of `node` as Linux's `of_get_mac_address` does: the first of these
// properties that is a valid unicast address (`is_valid_ether_addr`).
std::optional<std::array<uint8_t, 6>> MacAddress(fdf_devicetree::Node& node) {
  for (std::string_view name : {"mac-address", "local-mac-address", "address"}) {
    auto property = node.properties().find(name);
    if (property == node.properties().end()) {
      continue;
    }
    devicetree::ByteView bytes = property->second.AsBytes();
    std::array<uint8_t, 6> mac;
    if (bytes.size() != mac.size()) {
      continue;
    }
    std::ranges::copy(bytes, mac.begin());
    const bool multicast = mac[0] & 0x01;
    const bool zero = std::ranges::all_of(mac, [](uint8_t b) { return b == 0; });
    if (!multicast && !zero) {
      return mac;
    }
  }
  return std::nullopt;
}

template <typename FidlType>
zx::result<fpbus::Metadata> Persist(const FidlType& value, std::string id) {
  fit::result persisted = fidl::Persist(value);
  if (persisted.is_error()) {
    fdf::error("Failed to persist {} metadata: {}", id,
               persisted.error_value().FormatDescription());
    return zx::error(persisted.error_value().status());
  }
  return zx::ok(fpbus::Metadata{{.id = std::move(id), .data = std::move(persisted.value())}});
}

}  // namespace

std::string Rp1Visitor::MetadataId(uint64_t offset, std::string_view id) {
  return std::format("{:x}/{}", offset, id);
}

zx::result<> Rp1Visitor::Visit(fdf_devicetree::Node& node,
                               const devicetree::PropertyDecoder& /*decoder*/) {
  if (IsRp1(node)) {
    return VisitRp1(node);
  }
  if (rp1_id_ && IsBelow(node, *rp1_id_)) {
    return VisitChild(node);
  }
  return zx::ok();
}

zx::result<> Rp1Visitor::VisitRp1(fdf_devicetree::Node& node) {
  if (rp1_id_) {
    fdf::warn("Skipping '{}': an RP1 node was visited already", node.path());
    return zx::ok();
  }
  zx::result address_cells = node.GetProperty<uint32_t>("#address-cells");
  zx::result size_cells = node.GetProperty<uint32_t>("#size-cells");
  zx::result parent_address_cells =
      node.parent().GetNode()->GetProperty<uint32_t>("#address-cells");
  zx::result ranges = node.GetProperty<std::vector<uint32_t>>("ranges");
  if (address_cells.is_error() || size_cells.is_error() || parent_address_cells.is_error() ||
      ranges.is_error()) {
    fdf::error("RP1 node '{}' has no #address-cells, #size-cells or ranges", node.path());
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  const size_t entry_cells = *address_cells + *parent_address_cells + *size_cells;
  if (entry_cells == 0 || ranges->size() % entry_cells != 0) {
    fdf::error("RP1 node '{}' has invalid ranges", node.path());
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  for (size_t i = 0; i < ranges->size(); i += entry_cells) {
    std::optional child = ReadAddress(*ranges, i, *address_cells);
    std::optional parent = ReadAddress(*ranges, i + *address_cells, *parent_address_cells);
    std::optional size =
        ReadCells(*ranges, i + *address_cells + *parent_address_cells, *size_cells);
    if (!child || !parent || !size) {
      fdf::error("RP1 node '{}' has invalid ranges", node.path());
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    ranges_.push_back({.child_address = *child, .parent_address = *parent, .size = *size});
  }
  rp1_id_ = node.id();
  rp1_address_cells_ = *address_cells;
  rp1_size_cells_ = *size_cells;

  zx::result dma_ranges = DmaRanges(node);
  if (dma_ranges.is_error()) {
    fdf::warn("RP1 node '{}' has invalid dma-ranges, its peripherals can't do DMA: {}", node.path(),
              dma_ranges);
  } else {
    dma_ranges_ = std::move(dma_ranges.value());
  }

  // The PCI bus driver's node of RP1's PCI function.
  node.AddNodeSpec(fuchsia_driver_framework::ParentSpec2{{
      .bind_rules =
          {
              fdf::MakeAcceptBindRule(bind_fuchsia::SERVICE, kPciService),
              fdf::MakeAcceptBindRule(bind_fuchsia::PCI_VID, kPciVendorId),
              fdf::MakeAcceptBindRule(bind_fuchsia::PCI_DID, kPciDeviceId),
          },
      .properties =
          {
              fdf::MakeProperty2(bind_fuchsia::SERVICE, kPciService),
              fdf::MakeProperty2(bind_fuchsia::PCI_VID, kPciVendorId),
              fdf::MakeProperty2(bind_fuchsia::PCI_DID, kPciDeviceId),
          },
  }});
  return zx::ok();
}

zx::result<> Rp1Visitor::VisitChild(fdf_devicetree::Node& node) {
  if (std::optional offset = Offset(node)) {
    if (zx::result result = AddPeripheralMetadata(node, *offset); result.is_error()) {
      return result.take_error();
    }
  }

  if (IsCompatible(node, kClockControllerCompatible)) {
    zx::result clock_cells = node.GetProperty<uint32_t>("#clock-cells");
    std::optional offset = Offset(node);
    if (!node.phandle() || clock_cells.is_error() || *clock_cells != 1 || !offset) {
      fdf::warn("RP1 clock controller '{}' has no phandle, #clock-cells = <1> or registers",
                node.path());
    } else if (clock_controller_) {
      fdf::warn("Skipping RP1 clock controller '{}': one was visited already", node.path());
    } else {
      clock_controller_ = Controller{.phandle = *node.phandle(), .offset = *offset};
    }
  }

  if (node.properties().contains("clocks")) {
    zx::result clocks = ClockSpecifiers(node, "clocks");
    if (clocks.is_error()) {
      fdf::warn("Node '{}' has invalid clocks: {}", node.path(), clocks);
    } else {
      zx::result names = node.GetProperty<std::vector<std::string>>("clock-names");
      const std::optional<uint64_t> consumer = Offset(node);
      for (size_t i = 0; i < clocks->size(); i++) {
        if (!(*clocks)[i]) {
          continue;
        }
        ClockReference reference{.clock = *(*clocks)[i], .consumer = consumer};
        if (names.is_ok() && i < names->size()) {
          reference.name = (*names)[i];
        }
        clock_references_.push_back(std::move(reference));
      }
    }
  }

  if (node.properties().contains("assigned-clocks")) {
    zx::result clocks = ClockSpecifiers(node, "assigned-clocks");
    zx::result parents = node.properties().contains("assigned-clock-parents")
                             ? ClockSpecifiers(node, "assigned-clock-parents")
                             : zx::ok(std::vector<std::optional<ClockSpecifier>>{});
    zx::result rates = node.properties().contains("assigned-clock-rates")
                           ? node.GetProperty<std::vector<uint32_t>>("assigned-clock-rates")
                           : zx::ok(std::vector<uint32_t>{});
    if (clocks.is_error() || parents.is_error() || rates.is_error()) {
      fdf::warn("Node '{}' has invalid assigned-clocks", node.path());
      return zx::ok();
    }
    std::vector<AssignedClock> assigned;
    for (size_t i = 0; i < clocks->size(); i++) {
      if (!(*clocks)[i]) {
        continue;
      }
      AssignedClock clock{.clock = *(*clocks)[i]};
      if (i < parents->size()) {
        clock.parent = (*parents)[i];
      }
      if (i < rates->size() && (*rates)[i] != 0) {
        clock.rate = (*rates)[i];
      }
      assigned.push_back(clock);
    }
    assigned_clocks_.push_back(std::move(assigned));
  }
  return zx::ok();
}

zx::result<std::vector<Rp1Visitor::DmaRange>> Rp1Visitor::DmaRanges(fdf_devicetree::Node& rp1) {
  // A window of a `dma-ranges`, with the PCI side's address space.
  struct Window {
    uint32_t space;
    uint64_t pci_address;
    uint64_t other_address;
    uint64_t size;
  };
  // Reads `dma-ranges` of `node`, whose PCI addresses are on the child side if `pci_is_child`.
  auto read = [](fdf_devicetree::Node& node, size_t child_cells, size_t parent_cells,
                 size_t size_cells, bool pci_is_child) -> zx::result<std::vector<Window>> {
    zx::result cells = node.GetProperty<std::vector<uint32_t>>("dma-ranges");
    if (cells.is_error()) {
      return cells.take_error();
    }
    const size_t entry_cells = child_cells + parent_cells + size_cells;
    if (cells->size() % entry_cells != 0) {
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    std::vector<Window> windows;
    for (size_t i = 0; i < cells->size(); i += entry_cells) {
      const size_t pci = pci_is_child ? i : i + child_cells;
      const size_t other = pci_is_child ? i + child_cells : i;
      const size_t other_cells = pci_is_child ? parent_cells : child_cells;
      std::optional pci_address = ReadAddress(*cells, pci, kPciAddressCells);
      std::optional other_address = ReadAddress(*cells, other, other_cells);
      std::optional size = ReadCells(*cells, i + child_cells + parent_cells, size_cells);
      if (!pci_address || !other_address || !size) {
        return zx::error(ZX_ERR_INVALID_ARGS);
      }
      windows.push_back({.space = (*cells)[pci] & kPciSpaceMask,
                         .pci_address = *pci_address,
                         .other_address = *other_address,
                         .size = *size});
    }
    return zx::ok(std::move(windows));
  };

  fdf_devicetree::Node* pcie = rp1.parent().GetNode();
  fdf_devicetree::Node* root = pcie ? pcie->parent().GetNode() : nullptr;
  if (!root) {
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  zx::result rp1_address_cells = rp1.GetProperty<uint32_t>("#address-cells");
  zx::result rp1_size_cells = rp1.GetProperty<uint32_t>("#size-cells");
  zx::result pcie_address_cells = pcie->GetProperty<uint32_t>("#address-cells");
  zx::result pcie_size_cells = pcie->GetProperty<uint32_t>("#size-cells");
  zx::result root_address_cells = root->GetProperty<uint32_t>("#address-cells");
  if (rp1_address_cells.is_error() || rp1_size_cells.is_error() || pcie_address_cells.is_error() ||
      pcie_size_cells.is_error() || root_address_cells.is_error() ||
      *pcie_address_cells != kPciAddressCells) {
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  // RP1's bus to PCI, and PCI to the CPU.
  zx::result rp1_windows =
      read(rp1, *rp1_address_cells, kPciAddressCells, *rp1_size_cells, /*pci_is_child=*/false);
  zx::result pcie_windows = read(*pcie, kPciAddressCells, *root_address_cells, *pcie_size_cells,
                                 /*pci_is_child=*/true);
  if (rp1_windows.is_error()) {
    return rp1_windows.take_error();
  }
  if (pcie_windows.is_error()) {
    return pcie_windows.take_error();
  }

  std::vector<DmaRange> ranges;
  for (const Window& outer : *rp1_windows) {
    for (const Window& inner : *pcie_windows) {
      if (outer.space != inner.space) {
        continue;
      }
      const uint64_t start = std::max(outer.pci_address, inner.pci_address);
      const uint64_t end = std::min(outer.pci_address + outer.size, inner.pci_address + inner.size);
      if (start >= end) {
        continue;
      }
      ranges.push_back({
          .device_address = outer.other_address + (start - outer.pci_address),
          .cpu_address = inner.other_address + (start - inner.pci_address),
          .size = end - start,
      });
    }
  }
  return zx::ok(std::move(ranges));
}

std::optional<uint64_t> Rp1Visitor::Offset(fdf_devicetree::Node& node) const {
  // Only the children of `rp1` are in its address space.
  fdf_devicetree::Node* parent = node.parent().GetNode();
  if (parent == nullptr || parent->id() != *rp1_id_) {
    return std::nullopt;
  }
  zx::result reg = node.GetProperty<std::vector<uint32_t>>("reg");
  if (reg.is_error()) {
    return std::nullopt;
  }
  std::optional address = ReadCells(*reg, 0, rp1_address_cells_);
  if (!address) {
    return std::nullopt;
  }
  for (const Range& range : ranges_) {
    if (*address >= range.child_address && *address - range.child_address < range.size) {
      return *address - range.child_address + range.parent_address;
    }
  }
  return std::nullopt;
}

zx::result<std::vector<std::optional<Rp1Visitor::ClockSpecifier>>> Rp1Visitor::ClockSpecifiers(
    fdf_devicetree::Node& node, std::string_view property) {
  zx::result cells = node.GetProperty<std::vector<uint32_t>>(property);
  if (cells.is_error()) {
    return cells.take_error();
  }
  std::vector<std::optional<ClockSpecifier>> specifiers;
  for (size_t i = 0; i < cells->size();) {
    const fdf_devicetree::Phandle phandle = (*cells)[i++];
    if (phandle == 0) {
      specifiers.push_back(std::nullopt);
      continue;
    }
    zx::result provider = node.GetReferenceNode(phandle);
    if (provider.is_error()) {
      return provider.take_error();
    }
    zx::result clock_cells = provider->GetNode()->GetProperty<uint32_t>("#clock-cells");
    if (clock_cells.is_error() || i + *clock_cells > cells->size()) {
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    ClockSpecifier specifier{.phandle = phandle};
    if (*clock_cells > 0) {
      specifier.id = (*cells)[i];
    }
    specifiers.push_back(specifier);
    i += *clock_cells;
  }
  return zx::ok(std::move(specifiers));
}

zx::result<> Rp1Visitor::AddPeripheralMetadata(fdf_devicetree::Node& node, uint64_t offset) {
  if (std::optional mac = MacAddress(node)) {
    fbootmetadata::MacAddressMetadata metadata{{.mac_address = fuchsia_net::MacAddress{*mac}}};
    zx::result persisted =
        Persist(metadata, MetadataId(offset, fbootmetadata::MacAddressMetadata::kSerializableName));
    if (persisted.is_error()) {
      return persisted.take_error();
    }
    peripheral_metadata_.push_back(std::move(persisted.value()));
  }

  if (!dma_ranges_.empty()) {
    std::vector<int64_t> cells;
    for (const DmaRange& range : dma_ranges_) {
      cells.push_back(static_cast<int64_t>(range.device_address));
      cells.push_back(static_cast<int64_t>(range.cpu_address));
      cells.push_back(static_cast<int64_t>(range.size));
    }
    fmetadata::Dictionary dictionary;
    dictionary.entries() = std::vector<fmetadata::DictionaryEntry>{
        {"dma-ranges", fmetadata::DictionaryValue::WithInt64Vec(std::move(cells))},
    };
    zx::result persisted = Persist(dictionary, MetadataId(offset, kDictionaryMetadataId));
    if (persisted.is_error()) {
      return persisted.take_error();
    }
    peripheral_metadata_.push_back(std::move(persisted.value()));
  }
  return zx::ok();
}

zx::result<> Rp1Visitor::FinalizeNode(fdf_devicetree::Node& node) {
  if (!rp1_id_ || node.id() != *rp1_id_) {
    return zx::ok();
  }
  for (fpbus::Metadata& metadata : peripheral_metadata_) {
    node.AddMetadata(std::move(metadata));
  }
  peripheral_metadata_.clear();
  if (!clock_controller_) {
    fdf::warn("RP1 node '{}' has no clock controller", node.path());
    return zx::ok();
  }
  return AddClockMetadata(node, *clock_controller_);
}

zx::result<> Rp1Visitor::AddClockMetadata(fdf_devicetree::Node& rp1, const Controller& controller) {
  auto is_controller = [&controller](const ClockSpecifier& clock) {
    return clock.phandle == controller.phandle && clock.id;
  };

  std::vector<fclockimpl::ClockNodeDescriptor> clock_nodes;
  // The clock references of each peripheral, by offset.
  std::map<uint64_t, std::vector<fclockimpl::ClockNodeDescriptor>> peripheral_references;
  for (const ClockReference& reference : clock_references_) {
    if (!is_controller(reference.clock)) {
      continue;
    }
    fclockimpl::ClockNodeDescriptor descriptor;
    descriptor.clock_id() = *reference.clock.id;
    descriptor.node_id() = static_cast<uint32_t>(clock_nodes.size());
    descriptor.name() = reference.name;
    if (reference.consumer) {
      peripheral_references[*reference.consumer].push_back(descriptor);
    }
    clock_nodes.push_back(std::move(descriptor));
  }
  fclockimpl::ClockIdsMetadata clock_ids;
  clock_ids.clock_nodes() = std::move(clock_nodes);

  std::vector<fclockimpl::InitStep> steps;
  for (const std::vector<AssignedClock>& assigned : assigned_clocks_) {
    for (const AssignedClock& clock : assigned) {
      if (!clock.parent || !is_controller(clock.clock)) {
        continue;
      }
      if (!is_controller(*clock.parent)) {
        fdf::warn("Skipping the assigned parent of RP1 clock {}: it isn't an RP1 clock",
                  *clock.clock.id);
        continue;
      }
      steps.push_back({{
          .id = *clock.clock.id,
          .call = fclockimpl::InitCall::WithInputIdx(*clock.parent->id),
      }});
    }
    for (const AssignedClock& clock : assigned) {
      if (clock.rate && is_controller(clock.clock)) {
        steps.push_back({{
            .id = *clock.clock.id,
            .call = fclockimpl::InitCall::WithRateHz(*clock.rate),
        }});
      }
    }
  }
  fclockimpl::InitMetadata init{{.steps = std::move(steps)}};

  zx::result clock_ids_metadata = Persist(
      clock_ids, MetadataId(controller.offset, fclockimpl::ClockIdsMetadata::kSerializableName));
  if (clock_ids_metadata.is_error()) {
    return clock_ids_metadata.take_error();
  }
  zx::result init_metadata =
      Persist(init, MetadataId(controller.offset, fclockimpl::InitMetadata::kSerializableName));
  if (init_metadata.is_error()) {
    return init_metadata.take_error();
  }
  rp1.AddMetadata(std::move(clock_ids_metadata.value()));
  rp1.AddMetadata(std::move(init_metadata.value()));

  for (auto& [offset, references] : peripheral_references) {
    fclockimpl::ClockIdsMetadata metadata;
    metadata.clock_nodes() = std::move(references);
    zx::result persisted = Persist(metadata, MetadataId(offset, kClockReferencesMetadataId));
    if (persisted.is_error()) {
      return persisted.take_error();
    }
    rp1.AddMetadata(std::move(persisted.value()));
  }
  return zx::ok();
}

}  // namespace rpi5_dt

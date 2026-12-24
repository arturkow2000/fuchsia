// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RP1_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RP1_VISITOR_H_

#include <lib/driver/devicetree/manager/visitor.h>

#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace rpi5_dt {

// Gives the rp1 driver what the devicetree says about RP1 (the `rp1` node below the PCIe root
// complex that RP1 is on, and its children), from the Linux bindings.
//
// The `rp1` node is published as a platform device with no resources, and a composite node spec
// that also has RP1's PCI function as a parent (by PCI vendor and device ID: `rp1` has no `reg`
// with a BDF), which the rp1 driver binds to. The PCI function's registers come from the PCI bus,
// so the platform device only carries metadata for the peripherals, which the rp1 driver forwards
// to their platform devices.
//
// The metadata of a peripheral has the ID `<offset>/<id>`, where `<offset>` is the offset in hex
// of the peripheral's registers in RP1's address space (the first entry of its `reg`, translated
// by the `ranges` of `rp1`, the same as in the rp1 driver's peripheral table) and `<id>` is the ID
// the peripheral's driver asks for. For now that's the clock controller (raspberrypi,rp1-clocks):
// - `fuchsia.hardware.clockimpl.ClockIdsMetadata`, with the clocks that the enabled nodes below
//   `rp1` reference in `clocks` (named after `clock-names`).
// - `fuchsia.hardware.clockimpl.InitMetadata`, with the `assigned-clock-parents` and
//   `assigned-clock-rates` of the controller and of the enabled nodes below `rp1`, in devicetree
//   order. As in Linux (`of_clk_set_defaults`), a node's parents are set before its rates, a rate
//   of 0 or a parent with a null phandle is skipped, and clocks aren't disabled first. A parent is
//   given as its clock ID, as the SDK's clock visitor does.
//
// Only the references to the RP1 clock controller are used: the other clocks that RP1's
// peripherals use (from the firmware) aren't served through it.
class Rp1Visitor : public fdf_devicetree::Visitor {
 public:
  // RP1's PCI vendor ID (Raspberry Pi) and device ID.
  static constexpr uint32_t kPciVendorId = 0x1de4;
  static constexpr uint32_t kPciDeviceId = 0x0001;

  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
  zx::result<> FinalizeNode(fdf_devicetree::Node& node) override;

  // Returns the ID of the metadata `id` of the peripheral at `offset` in RP1's address space.
  static std::string MetadataId(uint64_t offset, std::string_view id);

 private:
  // A clock specifier of a `clocks`-like property.
  struct ClockSpecifier {
    fdf_devicetree::Phandle phandle;
    // The first specifier cell: the clock ID for a controller with `#clock-cells = <1>`.
    std::optional<uint32_t> id;
  };

  // A clock that a node references in `clocks`.
  struct ClockReference {
    ClockSpecifier clock;
    std::optional<std::string> name;
  };

  // The `assigned-clock*` properties of a node, entry by entry.
  struct AssignedClock {
    ClockSpecifier clock;
    std::optional<ClockSpecifier> parent;
    std::optional<uint32_t> rate;
  };

  // A window of RP1's `ranges`, from its own address space to the PCI one.
  struct Range {
    uint64_t child_address;
    uint64_t parent_address;
    uint64_t size;
  };

  struct Controller {
    fdf_devicetree::Phandle phandle;
    // The offset of its registers in RP1's address space.
    uint64_t offset;
  };

  zx::result<> VisitRp1(fdf_devicetree::Node& node);
  zx::result<> VisitChild(fdf_devicetree::Node& node);
  std::optional<uint64_t> Offset(fdf_devicetree::Node& node) const;
  zx::result<> AddClockMetadata(fdf_devicetree::Node& rp1, const Controller& controller);

  // Returns the entries of the phandle array `property` of `node` whose provider has
  // `#clock-cells`, with nullopt for a null phandle. Fails if a phandle doesn't resolve.
  static zx::result<std::vector<std::optional<ClockSpecifier>>> ClockSpecifiers(
      fdf_devicetree::Node& node, std::string_view property);

  // The ID of the `rp1` node, once it's visited.
  std::optional<uint32_t> rp1_id_;
  uint32_t rp1_address_cells_ = 0;
  uint32_t rp1_size_cells_ = 0;
  std::vector<Range> ranges_;
  std::optional<Controller> clock_controller_;
  // The clock references and assignments of the nodes below `rp1`, in devicetree order.
  std::vector<ClockReference> clock_references_;
  std::vector<std::vector<AssignedClock>> assigned_clocks_;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_RP1_VISITOR_H_

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/linux-mmio-visitor.h"

#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/logging/cpp/logger.h>

#include <optional>
#include <string>
#include <vector>

namespace rpi5_dt {

zx::result<> LinuxMmioVisitor::Visit(fdf_devicetree::Node& node,
                                     const devicetree::PropertyDecoder& decoder) {
  if (node.register_type() != fdf_devicetree::RegisterType::kMmio) {
    return MmioVisitor::Visit(node, decoder);
  }
  const auto& properties = node.properties();
  auto reg_property = properties.find("reg");
  if (reg_property == properties.end()) {
    return MmioVisitor::Visit(node, decoder);
  }
  std::optional reg = reg_property->second.AsReg(decoder);
  if (!reg) {
    // Such as the `vc_mem` node that the firmware adds at boot.
    fdf::warn("Node '{}' has a reg that doesn't match the #address-cells and #size-cells of its "
              "parent, leaving its registers out",
              node.path());
    return zx::ok();
  }

  // The entries, as the SDK's visitor reads them: up to the first one of size 0.
  std::vector<std::optional<uint64_t>> bases;
  std::vector<uint64_t> lengths;
  bool all_translated = true;
  for (size_t i = 0; i < reg->size(); i++) {
    std::optional<uint64_t> length = (*reg)[i].size();
    std::optional<uint64_t> address = (*reg)[i].address();
    if (!length || *length == 0 || !address) {
      break;
    }
    std::optional<uint64_t> base = decoder.TranslateAddress(*address);
    all_translated = all_translated && base.has_value();
    bases.push_back(base);
    lengths.push_back(*length);
  }
  if (all_translated) {
    return MmioVisitor::Visit(node, decoder);
  }

  zx::result names = node.GetProperty<std::vector<std::string>>("reg-names");
  for (size_t i = 0; i < bases.size(); i++) {
    if (!bases[i]) {
      fdf::warn("Node '{}' reg entry {} isn't a CPU address, leaving it out", node.name(), i);
      continue;
    }
    fuchsia_hardware_platform_bus::Mmio mmio;
    mmio.base() = *bases[i];
    mmio.length() = lengths[i];
    if (names.is_ok() && i < names->size()) {
      mmio.name() = (*names)[i];
    }
    node.AddMmio(mmio);
  }
  return zx::ok();
}

}  // namespace rpi5_dt

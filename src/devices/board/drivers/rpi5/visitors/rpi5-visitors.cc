// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/rpi5-visitors.h"

#include <lib/driver/logging/cpp/logger.h>

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

// Returns whether `node` is one of dtc's generated nodes (`__symbols__`, `__fixups__`, ...) or the
// firmware's `__overrides__`, which describe the devicetree rather than hardware.
bool IsMetadataNode(fdf_devicetree::Node& node) { return node.name().starts_with("__"); }

}  // namespace

zx::result<> Rpi5Visitors::Visit(fdf_devicetree::Node& node,
                                 const devicetree::PropertyDecoder& decoder) {
  if (IsMetadataNode(node) || !IsEnabled(node)) {
    return zx::ok();
  }
  if (IsBehindPciHost(node)) {
    // Published only if `Rp1Visitor` gives it something (the `rp1` node).
    if (zx::result<> result = rp1_visitor_.Visit(node, decoder); result.is_error()) {
      fdf::warn("Failed to visit '{}', it may be published incompletely: {}", node.path(), result);
    }
    return zx::ok();
  }
  // A node that isn't visited has no bind properties or resources, so it isn't published.
  if (!names_.insert(node.fdf_name()).second) {
    fdf::warn("Skipping '{}': a node with the same name is published already", node.path());
    return zx::ok();
  }
  if (zx::result<> result = visitors_.Visit(node, decoder); result.is_error()) {
    // The firmware adds nodes at boot that aren't in the devicetree blobs this is tested with, and
    // an error would stop the walk of the whole devicetree.
    fdf::warn("Failed to visit '{}', it may be published incompletely: {}", node.path(), result);
  }
  return zx::ok();
}

zx::result<> Rpi5Visitors::FinalizeNode(fdf_devicetree::Node& node) {
  // Disabled nodes are finalized too, as the visitors finalize the references to them (a reset
  // controller lists the lines that its enabled consumers use, ...).
  if (IsMetadataNode(node)) {
    return zx::ok();
  }
  if (IsBehindPciHost(node)) {
    if (zx::result<> result = rp1_visitor_.FinalizeNode(node); result.is_error()) {
      fdf::warn("Failed to finalize '{}', it may be published incompletely: {}", node.path(),
                result);
    }
    return zx::ok();
  }
  if (zx::result<> result = visitors_.FinalizeNode(node); result.is_error()) {
    fdf::warn("Failed to finalize '{}', it may be published incompletely: {}", node.path(), result);
  }
  return zx::ok();
}

}  // namespace rpi5_dt

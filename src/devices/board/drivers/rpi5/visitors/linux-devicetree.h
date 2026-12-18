// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_DEVICETREE_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_DEVICETREE_H_

#include <lib/devicetree/devicetree.h>
#include <lib/driver/devicetree/manager/node.h>

#include <cstdint>
#include <optional>
#include <string_view>
#include <vector>

// Helpers for reading the devicetree that the Raspberry Pi firmware passes, which follows the Linux
// bindings rather than the Fuchsia ones.
namespace rpi5_dt {

// Returns whether `node` and all of its ancestors have no `status` or `status = "okay"`. As in
// Linux, the children of a disabled node are disabled too.
bool IsEnabled(fdf_devicetree::Node& node);

// Returns whether `node` is below a PCI host bridge (`device_type = "pci"`). Those nodes describe
// devices on the PCI bus (such as RP1 and its peripherals), whose addresses are PCI addresses.
bool IsBehindPciHost(fdf_devicetree::Node& node);

// Returns whether the compatible list of `node` contains `compatible`.
bool IsCompatible(fdf_devicetree::Node& node, std::string_view compatible);

// Returns the interrupt parent of `node` as Linux finds it (`of_irq_find_parent`): the node in
// `interrupt-parent` of the node itself or, if it has none, of its closest ancestor that has one,
// skipping the nodes that aren't interrupt controllers (no `#interrupt-cells`).
fdf_devicetree::Node* InterruptParent(fdf_devicetree::Node& node);

// Returns the 32-bit cells of a property value.
std::vector<uint32_t> Cells(devicetree::ByteView bytes);

// Returns the value of the `count` cells starting at `cells[index]`, most significant first, or
// nullopt if they don't fit in 64 bits or in `cells`.
std::optional<uint64_t> ReadCells(const std::vector<uint32_t>& cells, size_t index, size_t count);

// Translates `address`, a DMA address on the bus that `decoder`'s node is on, to a DMA address on
// the root bus through the `dma-ranges` of the ancestors. A bus without `dma-ranges` is treated as
// an identity mapping.
std::optional<uint64_t> TranslateDmaAddress(const devicetree::PropertyDecoder& decoder,
                                            uint64_t address);

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_LINUX_DEVICETREE_H_

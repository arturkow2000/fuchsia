// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_GPIO_VISITOR_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_GPIO_VISITOR_H_

#include <fidl/fuchsia.hardware.pinimpl/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <lib/driver/devicetree/manager/visitor.h>

#include <map>
#include <string>
#include <vector>

namespace rpi5_dt {

// Gives the brcmstb-gpio driver what it needs about a BCM2712 GPIO controller (brcm,brcmstb-gpio),
// from the Linux bindings:
// - The registers of its pin controller, as the MMIO "pinctrl" (the controller's own registers are
//   MMIO 0, from its `reg`).
// - `fuchsia.driver.metadata.Dictionary` metadata with `pinctrl-compatible` (the pin controller's
//   `compatible`, which tells the stepping) and `gpio-bank-widths` (`brcm,gpio-bank-widths`).
// - `fuchsia.hardware.pinimpl.Metadata` with the named pins (`gpio-line-names`, indexed by
//   32 * bank + bit like the pins) and the GPIO hogs as init steps.
//
// The devicetree doesn't link a GPIO controller to its pin controller: Linux drives them with
// separate drivers. There are two of each: the always-on ones (brcm,bcm2712*-aon-pinctrl) go
// together, and so do the main ones (the GPIO controller is also brcm,bcm7445-gpio).
class BrcmstbGpioVisitor : public fdf_devicetree::Visitor {
 public:
  zx::result<> Visit(fdf_devicetree::Node& node,
                     const devicetree::PropertyDecoder& decoder) override;
  zx::result<> FinalizeNode(fdf_devicetree::Node& node) override;

 private:
  struct PinController {
    std::string compatible;
    bool always_on;
    fuchsia_hardware_platform_bus::Mmio mmio;
  };

  zx::result<> VisitPinController(fdf_devicetree::Node& node,
                                  const devicetree::PropertyDecoder& decoder,
                                  std::string compatible);
  zx::result<> VisitHog(fdf_devicetree::Node& node);

  std::vector<PinController> pin_controllers_;
  // The init steps of the GPIO hogs, by GPIO controller node ID.
  std::map<uint32_t, std::vector<fuchsia_hardware_pinimpl::InitStep>> hogs_;
};

}  // namespace rpi5_dt

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_VISITORS_BRCMSTB_GPIO_VISITOR_H_

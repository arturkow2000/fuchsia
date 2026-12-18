// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_BOARD_DRIVERS_RPI5_RPI5_H_
#define SRC_DEVICES_BOARD_DRIVERS_RPI5_RPI5_H_

#include <fidl/fuchsia.driver.framework/cpp/fidl.h>
#include <lib/driver/component/cpp/driver_base2.h>

namespace rpi5 {

// Raspberry Pi 5 (BCM2712) board driver. Publishes the SoC peripherals that are enabled in the
// devicetree that the firmware passes, with the bindings of Linux (as overlaid by config.txt).
class Rpi5 : public fdf::DriverBase2 {
 public:
  Rpi5() : fdf::DriverBase2("rpi5") {}

  zx::result<> Start(fdf::DriverContext context) override;

 private:
  fidl::SyncClient<fuchsia_driver_framework::Node> node_;
};

}  // namespace rpi5

#endif  // SRC_DEVICES_BOARD_DRIVERS_RPI5_RPI5_H_

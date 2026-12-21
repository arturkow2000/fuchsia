// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include <lib/async-loop/cpp/loop.h>
#include <lib/async-loop/default.h>
#include <lib/driver/devicetree/testing/board-test-helper.h>

#include <string>
#include <vector>

#include <bind/fuchsia/raspberrypi/platform/cpp/bind.h>
#include <gtest/gtest.h>

namespace rpi5 {

namespace {

const zbi_platform_id_t kPlatformId = {
    .vid = bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_VID_RASPBERRYPI,
    .pid = bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_PID_RPI5,
    .board_name = "rpi5",
};

}  // namespace

// Starts the board driver with the devicetree that the firmware passes to a Raspberry Pi 5, and
// checks that it publishes the SoC peripherals that drivers exist for.
class Rpi5DevicetreeTest : public testing::Test {
 public:
  Rpi5DevicetreeTest()
      : board_test_("/pkg/test-data/bcm2712-rpi-5-b.dtb", kPlatformId, loop_.dispatcher(),
                    /*dtr_v2*/ true) {
    loop_.StartThread("test-realm");
    board_test_.SetupRealm();
  }

 protected:
  async::Loop loop_{&kAsyncLoopConfigNoAttachToCurrentThread};
  fdf_devicetree::testing::BoardTestHelper board_test_;
};

TEST_F(Rpi5DevicetreeTest, DevicetreeEnumeration) {
  std::vector<std::string> device_node_paths = {
      "sys/platform/gpio-7d508500",
      "sys/platform/gpio-7d517c00",
      "sys/platform/msi-controller-1000130000",
      "sys/platform/pcie-1000120000",
      "sys/platform/reset-controller-119500",
      "sys/platform/reset-controller-1504318",
      "sys/platform/pt/dt-root",
  };
  ASSERT_TRUE(board_test_.StartRealm().is_ok());
  ASSERT_TRUE(board_test_.WaitOnDevices(device_node_paths).is_ok());
}

}  // namespace rpi5

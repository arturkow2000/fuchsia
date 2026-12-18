// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/rpi5.h"

#include <fidl/fuchsia.driver.framework/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/driver/fidl.h>
#include <lib/driver/component/cpp/driver_export2.h>
#include <lib/driver/devicetree/manager/manager.h>
#include <lib/driver/devicetree/manager/publisher-dev.h>
#include <lib/driver/logging/cpp/logger.h>

#include "src/devices/board/drivers/rpi5/visitors/rpi5-visitors.h"

namespace rpi5 {

zx::result<> Rpi5::Start(fdf::DriverContext context) {
  node_.Bind(take_node());

  zx::result manager = fdf_devicetree::Manager::CreateFromNamespace(context.incoming());
  if (manager.is_error()) {
    fdf::error("Failed to create devicetree manager: {}", manager.error_value());
    return manager.take_error();
  }

  rpi5_dt::Rpi5Visitors visitors;
  if (zx::result<> status = manager->Walk(visitors); status.is_error()) {
    fdf::error("Failed to walk the devicetree: {}", status);
    return status.take_error();
  }

  zx::result pbus =
      context.incoming().Connect<fuchsia_hardware_platform_bus::Service::PlatformBus>();
  if (pbus.is_error()) {
    fdf::error("Failed to connect to platform bus: {}", pbus);
    return pbus.take_error();
  }

  zx::result composite_manager =
      context.incoming().Connect<fuchsia_driver_framework::CompositeNodeManager>();
  if (composite_manager.is_error()) {
    fdf::error("Failed to connect to composite node manager: {}", composite_manager);
    return composite_manager.take_error();
  }

  fdf::WireSyncClient pbus_client(std::move(pbus.value()));
  fidl::SyncClient composite_manager_client(std::move(composite_manager.value()));
  fdf_devicetree::PublisherDev publisher(pbus_client, composite_manager_client, node_);
  if (zx::result<> status = manager->PublishDevices(publisher); status.is_error()) {
    fdf::error("Failed to publish devices: {}", status);
    return status.take_error();
  }
  return zx::ok();
}

}  // namespace rpi5

FUCHSIA_DRIVER_EXPORT2(rpi5::Rpi5);

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/pci/drivers/brcmstb-pcie/brcmstb-pcie.h"

#include <fidl/fuchsia.hardware.platform.device/cpp/wire.h>
#include <fidl/fuchsia.kernel/cpp/wire.h>
#include <lib/driver/component/cpp/node_add_args.h>
#include <lib/driver/logging/cpp/logger.h>
#include <lib/driver/platform-device/cpp/pdev.h>
#include <lib/zx/clock.h>
#include <lib/zx/eventpair.h>
#include <lib/zx/time.h>

#include <bit>
#include <limits>
#include <span>
#include <string_view>
#include <utility>

#include <bind/fuchsia/cpp/bind.h>
#include <fbl/algorithm.h>

#include "src/devices/pci/drivers/brcmstb-pcie/registers.h"

namespace brcmstb_pcie {

namespace {

// The bits of the `phys.hi` cell of a devicetree PCI address.
constexpr uint32_t kSpaceCodeShift = 24;
constexpr uint32_t kSpaceCodeMask = 0x3;
constexpr uint32_t kPrefetchable = 1u << 30;

// The number of integers describing a window in the metadata.
constexpr size_t kRangeCells = 4;

// PlatformInfo.name is at most 8 characters.
constexpr size_t kMaxNameLength = 8;

constexpr uint64_t kMiB = 1024 * 1024;
constexpr uint64_t k4GiB = uint64_t{1} << 32;

// The bus of the root port.
constexpr uint8_t kRootBus = 0;
// The granularity of the memory windows of the root port.
constexpr uint64_t kBridgeWindowGranularity = uint64_t{1} << kBridgeWindowShift;
// The highest bases of the windows of the root port, which disable them with a limit of 0.
constexpr uint32_t kDisabledIoBase = 0xf;
constexpr uint32_t kDisabledMemoryBase = 0xfff;
// The alignment of the CPU address of an inbound window (`UbusBarConfigRemapLo.address`).
constexpr uint64_t kInboundCpuAlignment = 0x1000;

// The PHY settings for the 54 MHz reference clock of the BCM2712: the PHY register block, and the
// values of its registers (`brcm_pcie_post_setup_bcm2712`).
constexpr uint16_t kRefclkPhyBlock = 0x1600;
constexpr std::pair<uint8_t, uint16_t> kRefclkPhySettings[] = {
    {0x16, 0x50b9}, {0x17, 0xbda1}, {0x18, 0x0094}, {0x19, 0x97b4},
    {0x1b, 0x5030}, {0x1c, 0x5030}, {0x1e, 0x0007},
};
// The period of the 54 MHz power management clock, rounded down (18.52 ns).
constexpr uint32_t kPmClkPeriodNs = 0x12;
// The UBUS timeout, 250 ms, and the configuration retry timeout, about 240 ms, in clocks of
// 750 MHz. The UBUS timeout also ends configuration retries, so both have to be large.
constexpr uint32_t kUbusTimeout = 0xb2d'0000;
constexpr uint32_t kConfigRetryTimeout = 0xaba'0000;
// The number of AXI requests in flight to RAM on the steppings without the QoS timing fix.
constexpr uint32_t kAxiMaxOutstandingRequests = 15;

// How long the MDIO writes may take, and how often they're polled.
constexpr zx::duration kMdioTimeout = zx::usec(100);
constexpr zx::duration kMdioPollInterval = zx::usec(10);
// How long the bridge reset is held, and how long the SerDes takes to stabilize.
constexpr zx::duration kBridgeResetDelay = zx::usec(100);
constexpr zx::duration kSerdesDelay = zx::usec(100);
// How long the devices take to come up after PERST# is deasserted (PCIe CEM r5.0, 2.2), and how
// long the link may take after that, polled every `kLinkPollInterval`.
constexpr zx::duration kPerstDelay = zx::msec(100);
constexpr zx::duration kLinkTimeout = zx::msec(100);
constexpr zx::duration kLinkPollInterval = zx::msec(5);

// Returns the windows in `cells`, the value of `key`.
zx::result<std::vector<Range>> ParseRanges(std::string_view key, std::span<const int64_t> cells) {
  if (cells.size() % kRangeCells != 0) {
    fdf::error("{} has {} integers, not groups of {}", key, cells.size(), kRangeCells);
    return zx::error(ZX_ERR_INVALID_ARGS);
  }

  std::vector<Range> ranges;
  for (size_t i = 0; i < cells.size(); i += kRangeCells) {
    const int64_t phys_hi = cells[i];
    const auto pci_base = static_cast<uint64_t>(cells[i + 1]);
    const auto cpu_base = static_cast<uint64_t>(cells[i + 2]);
    const auto size = static_cast<uint64_t>(cells[i + 3]);
    if (phys_hi < 0 || phys_hi > std::numeric_limits<uint32_t>::max() || size == 0 ||
        pci_base + size < pci_base || cpu_base + size < cpu_base) {
      fdf::error("Invalid {} window {:#x} {:#x} {:#x} {:#x}", key, phys_hi, pci_base, cpu_base,
                 size);
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    const auto space = static_cast<AddressSpace>(
        (static_cast<uint32_t>(phys_hi) >> kSpaceCodeShift) & kSpaceCodeMask);
    ranges.push_back(Range{
        .space = space,
        .prefetchable = (phys_hi & kPrefetchable) != 0,
        .pci_base = pci_base,
        .cpu_base = cpu_base,
        .size = size,
    });
  }
  return zx::ok(std::move(ranges));
}

// Returns the error of a call to `fuchsia.hardware.reset/Reset`.
template <typename Result>
zx::result<> ResetResult(const Result& result) {
  if (!result.ok()) {
    return zx::error(result.status());
  }
  if (result->is_error()) {
    return zx::error(result->error_value());
  }
  return zx::ok();
}

}  // namespace

zx::result<Metadata> ParseMetadata(const fuchsia_driver_metadata::Dictionary& dictionary) {
  std::optional<std::vector<Range>> ranges;
  std::optional<std::vector<Range>> dma_ranges;
  std::optional<uint32_t> max_link_speed;
  std::optional<int64_t> msi_address;
  std::optional<int64_t> msi_offset;
  std::optional<int64_t> msi_count;
  std::optional<int64_t> msi_interrupt;
  for (const fuchsia_driver_metadata::DictionaryEntry& entry :
       dictionary.entries().value_or(std::vector<fuchsia_driver_metadata::DictionaryEntry>{})) {
    const std::string& key = entry.key();
    const fuchsia_driver_metadata::DictionaryValue& value = entry.value();
    if (key == kRangesKey || key == kDmaRangesKey) {
      if (value.Which() != fuchsia_driver_metadata::DictionaryValue::Tag::kInt64Vec) {
        fdf::error("{} is not a list of integers", key);
        return zx::error(ZX_ERR_INVALID_ARGS);
      }
      zx::result parsed = ParseRanges(key, value.int64_vec().value());
      if (parsed.is_error()) {
        return parsed.take_error();
      }
      (key == kRangesKey ? ranges : dma_ranges) = std::move(parsed.value());
    } else if (key == kMaxLinkSpeedKey) {
      if (value.Which() != fuchsia_driver_metadata::DictionaryValue::Tag::kInt64 ||
          value.int64().value() < 1 || value.int64().value() > 0xf) {
        fdf::error("{} is not a link speed", key);
        return zx::error(ZX_ERR_INVALID_ARGS);
      }
      max_link_speed = static_cast<uint32_t>(value.int64().value());
    } else if (key == kMsiAddressKey || key == kMsiOffsetKey || key == kMsiCountKey ||
               key == kMsiInterruptKey) {
      if (value.Which() != fuchsia_driver_metadata::DictionaryValue::Tag::kInt64) {
        fdf::error("{} is not an integer", key);
        return zx::error(ZX_ERR_INVALID_ARGS);
      }
      if (key == kMsiAddressKey) {
        msi_address = value.int64().value();
      } else if (key == kMsiOffsetKey) {
        msi_offset = value.int64().value();
      } else if (key == kMsiCountKey) {
        msi_count = value.int64().value();
      } else {
        msi_interrupt = value.int64().value();
      }
    } else {
      fdf::warn("Ignoring metadata entry {}", key);
    }
  }
  for (auto [value, key] :
       {std::pair(&ranges, kRangesKey), std::pair(&dma_ranges, kDmaRangesKey)}) {
    if (!value->has_value()) {
      fdf::error("{} is not set", key);
      return zx::error(ZX_ERR_NOT_FOUND);
    }
  }

  std::optional<MsiMetadata> msi;
  if (msi_address || msi_offset || msi_count || msi_interrupt) {
    if (!msi_address || !msi_offset || !msi_count || !msi_interrupt) {
      fdf::error("{}, {}, {} and {} are not all set", kMsiAddressKey, kMsiOffsetKey, kMsiCountKey,
                 kMsiInterruptKey);
      return zx::error(ZX_ERR_NOT_FOUND);
    }
    // The MIP has a bit for each MSI in its registers, the offset included.
    constexpr int64_t kMsis = kMipMsiCount;
    if (*msi_offset < 0 || *msi_offset > kMsis || *msi_count <= 0 ||
        *msi_count > kMsis - *msi_offset) {
      fdf::error("{} MSIs from {} don't fit in the {} of the MIP", *msi_count, *msi_offset,
                 kMipMsiCount);
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    if (*msi_interrupt < 0 ||
        *msi_interrupt > std::numeric_limits<uint32_t>::max() - *msi_count + 1) {
      fdf::error("{} is not an interrupt", kMsiInterruptKey);
      return zx::error(ZX_ERR_INVALID_ARGS);
    }
    msi = MsiMetadata{
        .address = static_cast<uint64_t>(*msi_address),
        .offset = static_cast<uint32_t>(*msi_offset),
        .count = static_cast<uint32_t>(*msi_count),
        .interrupt = static_cast<uint32_t>(*msi_interrupt),
    };
  }

  return zx::ok(Metadata{
      .ranges = std::move(*ranges),
      .dma_ranges = std::move(*dma_ranges),
      .max_link_speed = max_link_speed,
      .msi = msi,
  });
}

uint32_t EncodeInboundWindowSize(uint64_t size) {
  if (!std::has_single_bit(size)) {
    return 0;
  }
  const auto log2 = static_cast<uint32_t>(std::countr_zero(size));
  if (log2 >= 12 && log2 <= 15) {
    // 4 KiB to 32 KiB.
    return log2 - 12 + 0x1c;
  }
  if (log2 >= 16 && log2 <= 36) {
    // 64 KiB to 64 GiB.
    return log2 - 15;
  }
  return 0;
}

zx::result<> SetOutboundWindow(fdf::MmioBuffer& mmio, uint32_t window, const Range& range) {
  if (window >= kOutboundWindowCount) {
    fdf::error("Too many outbound windows");
    return zx::error(ZX_ERR_OUT_OF_RANGE);
  }
  const uint64_t base_mb = range.cpu_base / kMiB;
  const uint64_t limit_mb = (range.cpu_base + range.size - 1) / kMiB;
  constexpr uint64_t kMaxMb = (1ull << (kWindowMbLowBits + 8)) - 1;
  if (range.cpu_base % kMiB != 0 || limit_mb > kMaxMb) {
    fdf::error("Outbound window at {:#x} size {:#x} is not supported", range.cpu_base, range.size);
    return zx::error(ZX_ERR_NOT_SUPPORTED);
  }
  constexpr uint64_t kLowMbMask = (1ull << kWindowMbLowBits) - 1;

  CpuToPcieMemWinLo::Get(window).FromValue(static_cast<uint32_t>(range.pci_base)).WriteTo(&mmio);
  CpuToPcieMemWinHi::Get(window)
      .FromValue(static_cast<uint32_t>(range.pci_base >> 32))
      .WriteTo(&mmio);
  CpuToPcieMemWinBaseLimit::Get(window)
      .ReadFrom(&mmio)
      .set_base_mb(base_mb & kLowMbMask)
      .set_limit_mb(limit_mb & kLowMbMask)
      .WriteTo(&mmio);
  CpuToPcieMemWinBaseHi::Get(window)
      .ReadFrom(&mmio)
      .set_base_mb(static_cast<uint32_t>(base_mb >> kWindowMbLowBits))
      .WriteTo(&mmio);
  CpuToPcieMemWinLimitHi::Get(window)
      .ReadFrom(&mmio)
      .set_limit_mb(static_cast<uint32_t>(limit_mb >> kWindowMbLowBits))
      .WriteTo(&mmio);
  return zx::ok();
}

zx::result<> SetInboundWindow(fdf::MmioBuffer& mmio, uint32_t window, const Range& range) {
  if (window < 1 || window > kInboundWindowCount) {
    fdf::error("Too many inbound windows");
    return zx::error(ZX_ERR_OUT_OF_RANGE);
  }
  const uint32_t size = EncodeInboundWindowSize(range.size);
  if (size == 0 || range.pci_base % range.size != 0 || range.cpu_base % kInboundCpuAlignment != 0) {
    fdf::error("Inbound window at {:#x} size {:#x} is not supported", range.pci_base, range.size);
    return zx::error(ZX_ERR_NOT_SUPPORTED);
  }

  RcBarConfigLo::Get(window)
      .FromValue(0)
      .set_address(static_cast<uint32_t>(range.pci_base))
      .set_size(size)
      .WriteTo(&mmio);
  RcBarConfigHi::Get(window).FromValue(static_cast<uint32_t>(range.pci_base >> 32)).WriteTo(&mmio);
  UbusBarConfigRemapLo::Get(window)
      .FromValue(0)
      .set_address(static_cast<uint32_t>(range.cpu_base))
      .set_access_en(true)
      .WriteTo(&mmio);
  UbusBarConfigRemapHi::Get(window)
      .FromValue(static_cast<uint32_t>(range.cpu_base >> 32))
      .WriteTo(&mmio);
  return zx::ok();
}

zx::result<Range> FindBarWindow(const std::vector<Range>& ranges) {
  for (const Range& range : ranges) {
    if (range.space != AddressSpace::kMemory32 || range.prefetchable) {
      continue;
    }
    const uint64_t pci_base = fbl::round_up(range.pci_base, kBridgeWindowGranularity);
    const uint64_t pci_end = fbl::round_down(range.pci_base + range.size, kBridgeWindowGranularity);
    if (pci_end <= pci_base || pci_end > k4GiB || (range.cpu_base - range.pci_base) % k4GiB != 0) {
      fdf::error(
          "Unsupported window: CPU {:#x} -> PCI {:#x}, size {:#x} (it must be below 4 GiB, and "
          "translate by a multiple of 4 GiB)",
          range.cpu_base, range.pci_base, range.size);
      return zx::error(ZX_ERR_NOT_SUPPORTED);
    }
    return zx::ok(Range{
        .space = AddressSpace::kMemory32,
        .prefetchable = false,
        .pci_base = pci_base,
        .cpu_base = range.cpu_base + (pci_base - range.pci_base),
        .size = pci_end - pci_base,
    });
  }
  fdf::error("No non-prefetchable 32-bit window");
  return zx::error(ZX_ERR_NOT_FOUND);
}

zx::result<zx_paddr_t> PciToCpu(const Range& window, uint64_t pci_address, uint64_t size) {
  if (pci_address < window.pci_base || size > window.size ||
      pci_address - window.pci_base > window.size - size) {
    return zx::error(ZX_ERR_OUT_OF_RANGE);
  }
  return zx::ok(window.cpu_base + (pci_address - window.pci_base));
}

void ConfigureRootPort(fdf::MmioBuffer& mmio, const Range& bar_window) {
  RootPortBusNumbers::Get()
      .ReadFrom(&mmio)
      .set_primary_bus(kRootBus)
      .set_secondary_bus(kDownstreamBus)
      .set_subordinate_bus(kDownstreamBus)
      .WriteTo(&mmio);

  // A window is disabled by a base above its limit.
  RootPortIoBaseLimit::Get().ReadFrom(&mmio).set_base(kDisabledIoBase).set_limit(0).WriteTo(&mmio);
  RootPortIoBaseLimitUpper::Get().FromValue(0).WriteTo(&mmio);

  const uint64_t pci_limit = bar_window.pci_base + bar_window.size - 1;
  RootPortMemoryBaseLimit::Get()
      .ReadFrom(&mmio)
      .set_base(static_cast<uint32_t>(bar_window.pci_base >> kBridgeWindowShift))
      .set_limit(static_cast<uint32_t>(pci_limit >> kBridgeWindowShift))
      .WriteTo(&mmio);

  RootPortPrefetchableBaseLimit::Get()
      .ReadFrom(&mmio)
      .set_base(kDisabledMemoryBase)
      .set_limit(0)
      .WriteTo(&mmio);
  RootPortPrefetchableBaseUpper::Get().FromValue(0).WriteTo(&mmio);
  RootPortPrefetchableLimitUpper::Get().FromValue(0).WriteTo(&mmio);
}

zx::result<> SetMsixEntry(zx::vmo table, uint64_t table_offset, uint32_t index, uint64_t address,
                          uint32_t data, uint32_t cache_policy) {
  uint64_t offset;
  if (!table.is_valid() || __builtin_mul_overflow(uint64_t{index}, kMsixEntrySize, &offset) ||
      __builtin_add_overflow(offset, table_offset, &offset)) {
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  zx::result entry =
      fdf::MmioBuffer::Create(offset, kMsixEntrySize, std::move(table), cache_policy);
  if (entry.is_error()) {
    return entry.take_error();
  }
  // As `MsixInterruptDispatcherImpl`: the vector is masked while it changes.
  fdf::MmioBuffer& mmio = entry.value();
  MsixVectorControl::Get().ReadFrom(&mmio).set_masked(true).WriteTo(&mmio);
  MsixMessageAddress::Get().FromValue(0).set_address(static_cast<uint32_t>(address)).WriteTo(&mmio);
  MsixMessageUpperAddress::Get()
      .FromValue(0)
      .set_address(static_cast<uint32_t>(address >> 32))
      .WriteTo(&mmio);
  MsixMessageData::Get().FromValue(0).set_data(data).WriteTo(&mmio);
  MsixVectorControl::Get().ReadFrom(&mmio).set_masked(false).WriteTo(&mmio);
  return zx::ok();
}

zx::result<> BrcmstbPcie::Start(fdf::DriverContext context) {
  name_ = context.node_name().value_or("pcie").substr(0, kMaxNameLength);
  std::unique_ptr<fdf::Namespace> incoming = context.take_incoming();

  zx::result pdev_client =
      incoming->Connect<fuchsia_hardware_platform_device::Service::Device>("pdev");
  if (pdev_client.is_error()) {
    fdf::error("Failed to connect to the platform device: {}", pdev_client);
    return pdev_client.take_error();
  }
  fdf::PDev pdev(std::move(pdev_client.value()));

  zx::result mmio = pdev.MapMmio(0);
  if (mmio.is_error()) {
    fdf::error("Failed to map the controller registers: {}", mmio);
    return mmio.take_error();
  }
  mmio_.emplace(std::move(mmio.value()));

  zx::result bti = pdev.GetBti(0);
  if (bti.is_error()) {
    fdf::error("Failed to get the BTI: {}", bti);
    return bti.take_error();
  }
  bti_ = std::move(bti.value());

  zx::result dictionary =
      pdev.GetFidlMetadata<fuchsia_driver_metadata::Dictionary>(kDictionaryMetadataId);
  if (dictionary.is_error()) {
    fdf::error("Failed to get the metadata: {}", dictionary);
    return dictionary.take_error();
  }
  zx::result metadata = ParseMetadata(dictionary.value());
  if (metadata.is_error()) {
    return metadata.take_error();
  }
  metadata_ = std::move(metadata.value());

  if (metadata_.msi) {
    if (zx::result result = InitMip(*incoming); result.is_error()) {
      return result.take_error();
    }
  } else {
    fdf::warn("No MSI controller, the devices get no MSIs");
  }

  for (auto [reset, name] : {std::pair(&rescal_, "rescal"), std::pair(&bridge_, "bridge")}) {
    zx::result client = incoming->Connect<fuchsia_hardware_reset::Service::Reset>(name);
    if (client.is_error()) {
      fdf::error("Failed to connect to reset {}: {}", name, client);
      return client.take_error();
    }
    reset->Bind(std::move(client.value()));
  }

  zx::result mmio_resource = incoming->Connect<fuchsia_kernel::MmioResource>();
  if (mmio_resource.is_error()) {
    fdf::error("Failed to connect to the MMIO resource: {}", mmio_resource);
    return mmio_resource.take_error();
  }
  fidl::WireResult mmio_resource_result = fidl::WireCall(mmio_resource.value())->Get();
  if (!mmio_resource_result.ok()) {
    fdf::error("Failed to get the MMIO resource: {}", mmio_resource_result.status_string());
    return zx::error(mmio_resource_result.status());
  }
  mmio_resource_ = std::move(mmio_resource_result.value().resource);

  // RP1 only has 32-bit non-prefetchable BARs, so only that window is handed out. The other
  // windows are still programmed in the controller, as Linux does. See README.md.
  zx::result bar_window = FindBarWindow(metadata_.ranges);
  if (bar_window.is_error()) {
    return bar_window.take_error();
  }
  bar_window_ = bar_window.value();
  // The MSIs come from the MIP rather than the kernel, and the I/O space is not supported.
  root_host_.emplace(zx::unowned_resource(), mmio_resource_.borrow(), zx::unowned_resource(),
                     PCI_ADDRESS_SPACE_MEMORY);
  if (zx::result result = root_host_->AddMmioRange(bar_window_.cpu_base, bar_window_.size);
      result.is_error()) {
    fdf::error("Failed to add window {:#x} size {:#x}: {}", bar_window_.cpu_base, bar_window_.size,
               result);
    return result.take_error();
  }

  if (zx::result result = InitHardware(); result.is_error()) {
    fdf::error("Failed to initialize the controller: {}", result);
    return result.take_error();
  }

  std::vector<fuchsia_driver_framework::Offer> offers;
  if (zx::result result = Serve(offers); result.is_error()) {
    return result.take_error();
  }
  std::vector<fuchsia_driver_framework::NodeProperty2> properties = {
      fdf::MakeProperty2(bind_fuchsia::SERVICE, fuchsia_hardware_pci_root::RootService::Name),
  };
  zx::result child = AddChild("pci-root", properties, offers);
  if (child.is_error()) {
    fdf::error("Failed to add child node 'pci-root': {}", child);
    return child.take_error();
  }
  node_controller_ = std::move(child.value());
  return zx::ok();
}

zx::result<> BrcmstbPcie::InitHardware() {
  // As `brcm_pcie_probe`.
  if (zx::result result = SetBridgeReset(false); result.is_error()) {
    return result.take_error();
  }
  if (zx::result result = ResetResult(rescal_->Toggle()); result.is_error()) {
    fdf::error("Failed to calibrate: {}", result);
    return result.take_error();
  }
  if (zx::result result = Setup(); result.is_error()) {
    return result.take_error();
  }
  fdf::info("Controller revision {:#x}", MiscRevision::Get().ReadFrom(&*mmio_).revision());
  if (zx::result result = StartLink(); result.is_error()) {
    return result.take_error();
  }
  // The PCI bus driver expects firmware to have set up the bridges. Set up the root port before
  // reaching the device, since the bus numbers decide the type of the configuration requests.
  ConfigureRootPort(*mmio_, bar_window_);
  fdf::info("Root port: bus {} -> {}, window PCI {:#x} size {:#x} at CPU {:#x}", kRootBus,
            kDownstreamBus, bar_window_.pci_base, bar_window_.size, bar_window_.cpu_base);
  return CheckDownstreamDevice();
}

zx::result<> BrcmstbPcie::CheckDownstreamDevice() {
  zx::result config = MapConfig({.bus_id = kDownstreamBus}, 0, sizeof(uint32_t));
  if (config.is_error()) {
    return config.take_error();
  }
  std::optional<uint32_t> config_offset = config.value();
  if (!config_offset.has_value()) {
    fdf::error("The link went down");
    return zx::error(ZX_ERR_IO);
  }

  auto id = ConfigId::Get(*config_offset).ReadFrom(&*mmio_);
  if (id.vendor_id() != kRp1VendorId || id.device_id() != kRp1DeviceId) {
    fdf::error("Found {:04x}:{:04x} on the link, but only RP1 ({:04x}:{:04x}) is supported",
               id.vendor_id(), id.device_id(), kRp1VendorId, kRp1DeviceId);
    return zx::error(ZX_ERR_NOT_SUPPORTED);
  }
  // A 64-bit BAR would get the upper half of the CPU address (see `GetAddressSpace`).
  for (uint32_t i = 0; i < kType0BarCount; i++) {
    auto bar = ConfigBar::Get(*config_offset, i).ReadFrom(&*mmio_);
    if (!bar.io() && bar.memory_type() == ConfigBar::kMemory64) {
      fdf::error("BAR {} of RP1 is 64-bit, but only 32-bit BARs are supported", i);
      return zx::error(ZX_ERR_NOT_SUPPORTED);
    }
  }
  fdf::info("Found RP1");
  return zx::ok();
}

zx::result<> BrcmstbPcie::SetBridgeReset(bool asserted) {
  zx::result result = asserted ? ResetResult(bridge_->Assert()) : ResetResult(bridge_->Deassert());
  if (result.is_error()) {
    fdf::error("Failed to {} the bridge reset: {}", asserted ? "assert" : "deassert", result);
  }
  return result;
}

zx::result<> BrcmstbPcie::Setup() {
  fdf::MmioBuffer& mmio = *mmio_;

  if (zx::result result = SetBridgeReset(true); result.is_error()) {
    return result.take_error();
  }
  zx::nanosleep(zx::deadline_after(kBridgeResetDelay));
  if (zx::result result = SetBridgeReset(false); result.is_error()) {
    return result.take_error();
  }

  HardDebug::Get().ReadFrom(&mmio).set_serdes_iddq(false).WriteTo(&mmio);
  zx::nanosleep(zx::deadline_after(kSerdesDelay));

  MiscCtrl::Get()
      .ReadFrom(&mmio)
      .set_scb_access_en(true)
      .set_cfg_read_ur_mode(true)
      .set_max_burst_size(MiscCtrl::kMaxBurst512)
      .set_pcie_rcb_mps_mode(true)
      .set_pcie_rcb_64b_mode(true)
      .WriteTo(&mmio);

  // Each inbound window is a view of the system bus, numbered from 1.
  for (uint32_t i = 0; i < metadata_.dma_ranges.size(); i++) {
    if (zx::result result = SetInboundWindow(mmio, i + 1, metadata_.dma_ranges[i]);
        result.is_error()) {
      return result.take_error();
    }
  }

  if (!PcieStatus::Get().ReadFrom(&mmio).port()) {
    fdf::error("The controller is an endpoint, not a root complex");
    return zx::error(ZX_ERR_NOT_SUPPORTED);
  }

  // Advertise L1 but not L0s, as the Raspberry Pi 5 devicetree (`aspm-no-l0s`).
  PrivLinkCapability::Get()
      .ReadFrom(&mmio)
      .set_aspm_support(PrivLinkCapability::kAspmL1)
      .WriteTo(&mmio);
  // The root port is a PCI-to-PCI bridge, not the default endpoint.
  PrivIdVal3::Get().ReadFrom(&mmio).set_class_code(PrivIdVal3::kPciToPciBridge).WriteTo(&mmio);

  uint32_t window = 0;
  for (const Range& range : metadata_.ranges) {
    if (range.space != AddressSpace::kMemory32 && range.space != AddressSpace::kMemory64) {
      continue;
    }
    if (zx::result result = SetOutboundWindow(mmio, window, range); result.is_error()) {
      return result.take_error();
    }
    fdf::info("Outbound window {}: CPU {:#x} -> PCI {:#x}, size {:#x}{}", window, range.cpu_base,
              range.pci_base, range.size, range.prefetchable ? ", prefetchable" : "");
    window++;
  }

  VendorSpecificReg1::Get()
      .ReadFrom(&mmio)
      .set_endian_mode_bar2(VendorSpecificReg1::kLittleEndian)
      .WriteTo(&mmio);

  return PostSetup();
}

zx::result<> BrcmstbPcie::PostSetup() {
  fdf::MmioBuffer& mmio = *mmio_;

  // Take the reference clock from the 54 MHz crystal.
  if (zx::result result = MdioWrite(kMdioPort0, kMdioSetAddr, kRefclkPhyBlock); result.is_error()) {
    return result.take_error();
  }
  for (auto [reg, value] : kRefclkPhySettings) {
    if (zx::result result = MdioWrite(kMdioPort0, reg, value); result.is_error()) {
      return result.take_error();
    }
  }
  zx::nanosleep(zx::deadline_after(zx::usec(100)));

  // Shorten the L1 substate timers.
  PlPhyCtl15::Get().ReadFrom(&mmio).set_pm_clk_period(kPmClkPeriodNs).WriteTo(&mmio);

  // The controller is behind a UBUS-AXI bridge: suppress the AXI error responses, and return all
  // ones for the failed reads instead.
  UbusCtrl::Get()
      .ReadFrom(&mmio)
      .set_ubus_pcie_reply_err_dis(true)
      .set_ubus_pcie_reply_decerr_dis(true)
      .WriteTo(&mmio);
  AxiReadErrorData::Get().FromValue(0xffff'ffff).WriteTo(&mmio);

  UbusTimeout::Get().FromValue(kUbusTimeout).WriteTo(&mmio);
  RcConfigRetryTimeout::Get().FromValue(kConfigRetryTimeout).WriteTo(&mmio);

  // Disable the broken QoS forwarding search, and set the fixes of the D0 stepping.
  AxiIntfCtrl::Get()
      .ReadFrom(&mmio)
      .set_reqfifo_en_qos_propagation(false)
      .set_en_rclk_qos_array_fix(true)
      .set_en_qos_update_timing_fix(true)
      .set_dis_qos_gating_in_master(true)
      .WriteTo(&mmio);
  // Without the timing fix (the C1 stepping), work around spurious QoS 0 assignments to the
  // inbound traffic by throttling the requests in flight to RAM.
  if (auto axi = AxiIntfCtrl::Get().ReadFrom(&mmio); !axi.en_qos_update_timing_fix()) {
    axi.set_master_max_outstanding_requests(kAxiMaxOutstandingRequests).WriteTo(&mmio);
  }

  // Don't let Vendor Defined Messages set the QoS.
  // TODO: Apply `brcm,vdm-qos-map`.
  MiscCtrl1::Get().ReadFrom(&mmio).set_en_vdm_qos_control(false).WriteTo(&mmio);
  return zx::ok();
}

zx::result<> BrcmstbPcie::StartLink() {
  fdf::MmioBuffer& mmio = *mmio_;

  if (metadata_.max_link_speed.has_value()) {
    PrivLinkCapability::Get()
        .ReadFrom(&mmio)
        .set_max_link_speed(*metadata_.max_link_speed)
        .WriteTo(&mmio);
    PcieLinkControl2::Get()
        .ReadFrom(&mmio)
        .set_target_link_speed(static_cast<uint16_t>(*metadata_.max_link_speed))
        .WriteTo(&mmio);
  }

  // Ignore CLKREQ# until the link is up.
  HardDebug::Get().ReadFrom(&mmio).clear_clkreq().WriteTo(&mmio);

  PcieCtrl::Get().ReadFrom(&mmio).set_perstb(true).WriteTo(&mmio);
  zx::nanosleep(zx::deadline_after(kPerstDelay));
  const zx::time deadline = zx::deadline_after(kLinkTimeout);
  while (!PcieStatus::Get().ReadFrom(&mmio).link_up()) {
    if (zx::clock::get_monotonic() >= deadline) {
      fdf::error("The link is down");
      return zx::error(ZX_ERR_TIMED_OUT);
    }
    zx::nanosleep(zx::deadline_after(kLinkPollInterval));
  }

  // The "default" CLKREQ# mode: L0s, L1 and L1 substates, without clock power management.
  HardDebug::Get().ReadFrom(&mmio).clear_clkreq().set_l1ss_enable(true).WriteTo(&mmio);

  auto link_status = PcieLinkStatus::Get().ReadFrom(&mmio);
  fdf::info("Link up: gen {} x{}", link_status.current_link_speed(),
            link_status.negotiated_link_width());

  // PERST# resets the root control, so enable the configuration retry status visibility again if
  // supported.
  if (PcieRootCapabilities::Get().ReadFrom(&mmio).crs_software_visibility()) {
    PcieRootControl::Get().ReadFrom(&mmio).set_crs_software_visibility_enable(true).WriteTo(&mmio);
  }
  return zx::ok();
}

zx::result<> BrcmstbPcie::MdioWrite(uint8_t port, uint8_t reg, uint16_t data) {
  fdf::MmioBuffer& mmio = *mmio_;
  MdioAddr::Get()
      .FromValue(0)
      .set_port_ext(port >> 4)
      .set_port(port & 0xf)
      .set_register_address(reg)
      .set_command(MdioAddr::kWrite)
      .WriteTo(&mmio);
  // Make sure the address is written before the data.
  MdioAddr::Get().ReadFrom(&mmio);
  MdioWriteData::Get().FromValue(0).set_busy(true).set_data(data).WriteTo(&mmio);

  const zx::time deadline = zx::deadline_after(kMdioTimeout);
  while (MdioWriteData::Get().ReadFrom(&mmio).busy()) {
    if (zx::clock::get_monotonic() >= deadline) {
      fdf::error("MDIO write of register {:#x} timed out", reg);
      return zx::error(ZX_ERR_TIMED_OUT);
    }
    zx::nanosleep(zx::deadline_after(kMdioPollInterval));
  }
  return zx::ok();
}

zx::result<> BrcmstbPcie::InitMip(fdf::Namespace& incoming) {
  zx::result client =
      incoming.Connect<fuchsia_hardware_platform_device::Service::Device>(kMipParentName);
  if (client.is_error()) {
    fdf::error("Failed to connect to the MIP: {}", client);
    return client.take_error();
  }
  fdf::PDev pdev(std::move(client.value()));

  zx::result mmio = pdev.MapMmio(0);
  if (mmio.is_error()) {
    fdf::error("Failed to map the MIP registers: {}", mmio);
    return mmio.take_error();
  }

  zx::result irq_resource = incoming.Connect<fuchsia_kernel::IrqResource>();
  if (irq_resource.is_error()) {
    fdf::error("Failed to connect to the IRQ resource: {}", irq_resource);
    return irq_resource.take_error();
  }
  fidl::WireResult irq_resource_result = fidl::WireCall(irq_resource.value())->Get();
  if (!irq_resource_result.ok()) {
    fdf::error("Failed to get the IRQ resource: {}", irq_resource_result.status_string());
    return zx::error(irq_resource_result.status());
  }
  const zx::resource& resource = irq_resource_result.value().resource;

  // The MIP raises an edge for each MSI.
  std::vector<zx::interrupt> interrupts;
  for (uint32_t msi = 0; msi < metadata_.msi->count; msi++) {
    const uint32_t vector = metadata_.msi->interrupt + msi;
    zx::interrupt interrupt;
    if (zx_status_t status =
            zx::interrupt::create(resource, vector, ZX_INTERRUPT_MODE_EDGE_HIGH, &interrupt);
        status != ZX_OK) {
      fdf::error("Failed to create interrupt {} of MSI {}: {}", vector, msi,
                 zx_status_get_string(status));
      return zx::error(status);
    }
    interrupts.push_back(std::move(interrupt));
  }
  mip_.emplace(std::move(mmio.value()), std::move(interrupts), metadata_.msi->address,
               metadata_.msi->offset);
  mip_->Init();
  return zx::ok();
}

zx::result<> BrcmstbPcie::Serve(std::vector<fuchsia_driver_framework::Offer>& offers) {
  fuchsia_hardware_pci_root::RootService::InstanceHandler root_handler({
      .root = root_bindings_.CreateHandler(this, dispatcher(), fidl::kIgnoreBindingClosure),
  });
  if (zx::result result =
          outgoing()->AddService<fuchsia_hardware_pci_root::RootService>(std::move(root_handler));
      result.is_error()) {
    fdf::error("Failed to add RootService: {}", result);
    return result.take_error();
  }
  offers.push_back(fdf::MakeOffer2<fuchsia_hardware_pci_root::RootService>());

  fuchsia_hardware_pci_root::ConfigService::InstanceHandler config_handler({
      .config = config_bindings_.CreateHandler(this, fdf::Dispatcher::GetCurrent()->get(),
                                               fidl::kIgnoreBindingClosure),
  });
  if (zx::result result = outgoing()->AddService<fuchsia_hardware_pci_root::ConfigService>(
          std::move(config_handler));
      result.is_error()) {
    fdf::error("Failed to add ConfigService: {}", result);
    return result.take_error();
  }
  offers.push_back(fdf::MakeOffer2<fuchsia_hardware_pci_root::ConfigService>());
  return zx::ok();
}

void BrcmstbPcie::GetBti(GetBtiRequestView request, GetBtiCompleter::Sync& completer) {
  // All the devices share the BTI of the controller.
  // TODO: The devices see RAM at other addresses than the CPU (the
  // inbound windows), which the BTI doesn't account for.
  if (request->index != 0) {
    completer.ReplyError(ZX_ERR_OUT_OF_RANGE);
    return;
  }
  zx::bti bti;
  if (zx_status_t status = bti_.duplicate(ZX_RIGHT_SAME_RIGHTS, &bti); status != ZX_OK) {
    completer.ReplyError(status);
    return;
  }
  completer.ReplySuccess(std::move(bti));
}

void BrcmstbPcie::GetPlatformInfo(GetPlatformInfoCompleter::Sync& completer) {
  fidl::Arena arena;
  fuchsia_hardware_pci_root::wire::PlatformInfo info{
      .name = fidl::StringView(arena, name_),
      .start_bus_num = kRootBus,
      .end_bus_num = kDownstreamBus,
      .segment_group = 0,
      // TODO: Route the legacy interrupts.
      .irq_routing = {},
      .parent_bdfs = {},
  };
  completer.ReplySuccess(info);
}

void BrcmstbPcie::GetCam(GetCamCompleter::Sync& completer) {
  // The configuration space is accessed through registers, served by `Config`.
  completer.ReplyError(ZX_ERR_NOT_SUPPORTED);
}

void BrcmstbPcie::GetLegacyInterrupt(GetLegacyInterruptRequestView request,
                                     GetLegacyInterruptCompleter::Sync& completer) {
  completer.ReplyError(ZX_ERR_NOT_FOUND);
}

void BrcmstbPcie::GetAddressSpace(GetAddressSpaceRequestView request,
                                  GetAddressSpaceCompleter::Sync& completer) {
  // The PCI bus driver only asks for the windows of the root port, as `ConfigureRootPort` set them:
  // the non-prefetchable one, from its low allocator, at the PCI address in the root port. The
  // other windows are disabled.
  if (request->type != fuchsia_hardware_pci_root::wire::AddressSpace::kMemory || !request->low) {
    completer.ReplyError(ZX_ERR_NOT_SUPPORTED);
    return;
  }
  zx::result cpu_base = PciToCpu(bar_window_, request->in_base, request->size);
  if (cpu_base.is_error()) {
    fdf::error("Window PCI {:#x} size {:#x} is outside of PCI {:#x} size {:#x}", request->in_base,
               request->size, bar_window_.pci_base, bar_window_.size);
    completer.ReplyError(cpu_base.status_value());
    return;
  }
  // The PCI bus driver uses the address it gets both to map the BARs, which needs the CPU address,
  // and to program them, which needs the PCI address. Hand out the CPU address: the 32-bit BARs
  // keep its lower half, which is the PCI address since the window translates by a multiple of
  // 4 GiB (see `FindBarWindow`). See README.md.
  zx::resource resource;
  zx::eventpair token;
  zx::result base =
      cpu_base.value() < k4GiB
          ? root_host_->AllocateMmio32Window(cpu_base.value(), request->size, &resource, &token)
          : root_host_->AllocateMmio64Window(cpu_base.value(), request->size, &resource, &token);
  if (base.is_error()) {
    completer.ReplyError(base.status_value());
    return;
  }
  completer.ReplySuccess(base.value(), std::move(resource), std::move(token));
}

void BrcmstbPcie::AllocateMsi(AllocateMsiRequestView request,
                              AllocateMsiCompleter::Sync& completer) {
  if (!mip_) {
    completer.ReplyError(ZX_ERR_NOT_SUPPORTED);
    return;
  }
  // `can_target_64bit` is ignored: the MSI address is the MIP's, and the PCI bus driver refuses it
  // itself for the devices that can only write to 32-bit addresses.
  const uint32_t count = request->msi_count;
  zx::result first = mip_->Allocate(count);
  if (first.is_error()) {
    fdf::error("Failed to allocate {} MSIs: {}", count, first);
    completer.ReplyError(first.status_value());
    return;
  }

  // The PCI bus driver holds the allocation as a handle, which it closes when it disables the MSIs
  // of the device: hand it one end of an event pair, and release the MSIs when it's closed.
  zx::eventpair peer;
  zx::eventpair allocation;
  zx_info_handle_basic_t info{};
  zx_status_t status = zx::eventpair::create(0, &peer, &allocation);
  if (status == ZX_OK) {
    status = allocation.get_info(ZX_INFO_HANDLE_BASIC, &info, sizeof(info), nullptr, nullptr);
  }
  if (status != ZX_OK) {
    mip_->Free(first.value(), count);
    completer.ReplyError(status);
    return;
  }
  const zx_koid_t koid = info.koid;
  auto wait = std::make_unique<async::WaitOnce>(peer.get(), ZX_EVENTPAIR_PEER_CLOSED);
  status =
      wait->Begin(dispatcher(), [this, koid](async_dispatcher_t*, async::WaitOnce*,
                                             zx_status_t wait_status, const zx_packet_signal_t*) {
        if (wait_status != ZX_OK) {
          // The driver is stopping.
          return;
        }
        auto allocation = msi_allocations_.find(koid);
        mip_->Free(allocation->second.first, allocation->second.count);
        msi_allocations_.erase(allocation);
      });
  if (status != ZX_OK) {
    mip_->Free(first.value(), count);
    completer.ReplyError(status);
    return;
  }
  msi_allocations_.emplace(koid, MsiAllocation{
                                     .first = first.value(),
                                     .count = count,
                                     .peer = std::move(peer),
                                     .wait = std::move(wait),
                                 });

  completer.ReplySuccess(zx::handle(allocation.release()),
                         fuchsia_hardware_pci_root::wire::MsiAllocationInfo{
                             .target_addr = mip_->address(),
                             .target_data = mip_->data(first.value()),
                             .irq_count = count,
                         });
}

void BrcmstbPcie::GetMsiHandle(GetMsiHandleRequestView request,
                               GetMsiHandleCompleter::Sync& completer) {
  if (!mip_) {
    completer.ReplyError(ZX_ERR_NOT_SUPPORTED);
    return;
  }
  zx_info_handle_basic_t info{};
  if (!request->allocation.is_valid() ||
      request->allocation.get_info(ZX_INFO_HANDLE_BASIC, &info, sizeof(info), nullptr, nullptr) !=
          ZX_OK) {
    completer.ReplyError(ZX_ERR_INVALID_ARGS);
    return;
  }
  auto allocation = msi_allocations_.find(info.koid);
  if (allocation == msi_allocations_.end()) {
    completer.ReplyError(ZX_ERR_NOT_FOUND);
    return;
  }
  if (request->msi_id >= allocation->second.count) {
    completer.ReplyError(ZX_ERR_OUT_OF_RANGE);
    return;
  }
  const uint32_t msi = allocation->second.first + request->msi_id;

  if (request->options == ZX_MSI_MODE_MSI_X) {
    if (zx::result result = SetMsixEntry(std::move(request->cfg_vmo), request->cfg_offset,
                                         request->msi_id, mip_->address(), mip_->data(msi));
        result.is_error()) {
      fdf::error("Failed to set MSI-X entry {}: {}", request->msi_id, result);
      completer.ReplyError(result.status_value());
      return;
    }
  } else if (request->options != 0) {
    completer.ReplyError(ZX_ERR_INVALID_ARGS);
    return;
  }
  // An MSI capability needs no setup: the PCI bus driver programmed it with the address and the
  // data of the first MSI, and the device adds the number of the message to the data. Its
  // vectors can't be masked individually.

  zx::result interrupt = mip_->GetInterrupt(msi);
  if (interrupt.is_error()) {
    completer.ReplyError(interrupt.status_value());
    return;
  }
  completer.ReplySuccess(std::move(interrupt.value()));
}

zx::result<std::optional<uint32_t>> BrcmstbPcie::MapConfig(
    const fuchsia_hardware_pci::wire::Bdf& address, uint16_t offset, size_t width) {
  if (address.device_id >= 32 || address.function_id >= 8 || offset % width != 0 ||
      offset + width > kConfigSize) {
    return zx::error(ZX_ERR_INVALID_ARGS);
  }
  // The root bus only has the root port, whose configuration space is in the registers.
  if (address.bus_id == 0) {
    if (address.device_id != 0 || address.function_id != 0) {
      return zx::ok(std::nullopt);
    }
    return zx::ok(kRootPortConfigOffset + offset);
  }
  // Only the device on the link is reachable: there is no bus number for buses behind it (see
  // README.md), and a link only has device 0.
  if (address.bus_id != kDownstreamBus || address.device_id != 0) {
    return zx::ok(std::nullopt);
  }
  // Accessing the other buses without the link aborts.
  if (!PcieStatus::Get().ReadFrom(&*mmio_).link_up()) {
    return zx::ok(std::nullopt);
  }
  ExtCfgIndex::Get()
      .FromValue(0)
      .set_bus(address.bus_id)
      .set_device(address.device_id)
      .set_function(address.function_id)
      .WriteTo(&*mmio_);
  return zx::ok(kExtCfgDataOffset + offset);
}

zx::result<uint32_t> BrcmstbPcie::ReadConfig(const fuchsia_hardware_pci::wire::Bdf& address,
                                             uint16_t offset, size_t width) {
  zx::result mapped = MapConfig(address, offset, width);
  if (mapped.is_error()) {
    return mapped.take_error();
  }
  std::optional<uint32_t> config_offset = *mapped;
  if (!config_offset.has_value()) {
    // No device answers.
    return zx::ok(width == 4 ? 0xffff'ffffu : (1u << (width * 8)) - 1);
  }
  switch (width) {
    case sizeof(uint8_t):
      return zx::ok(mmio_->Read8(*config_offset));
    case sizeof(uint16_t):
      return zx::ok(mmio_->Read16(*config_offset));
    default:
      return zx::ok(mmio_->Read32(*config_offset));
  }
}

zx::result<> BrcmstbPcie::WriteConfig(const fuchsia_hardware_pci::wire::Bdf& address,
                                      uint16_t offset, size_t width, uint32_t value) {
  zx::result mapped = MapConfig(address, offset, width);
  if (mapped.is_error()) {
    return mapped.take_error();
  }
  std::optional<uint32_t> config_offset = *mapped;
  if (!config_offset.has_value()) {
    return zx::ok();
  }
  switch (width) {
    case sizeof(uint8_t):
      mmio_->Write8(static_cast<uint8_t>(value), *config_offset);
      break;
    case sizeof(uint16_t):
      mmio_->Write16(static_cast<uint16_t>(value), *config_offset);
      break;
    default:
      mmio_->Write32(value, *config_offset);
      break;
  }
  return zx::ok();
}

void BrcmstbPcie::Read8(Read8RequestView request, fdf::Arena& arena,
                        Read8Completer::Sync& completer) {
  zx::result value = ReadConfig(request->address, request->offset, sizeof(uint8_t));
  if (value.is_error()) {
    completer.buffer(arena).ReplyError(value.status_value());
    return;
  }
  completer.buffer(arena).ReplySuccess(static_cast<uint8_t>(value.value()));
}

void BrcmstbPcie::Read16(Read16RequestView request, fdf::Arena& arena,
                         Read16Completer::Sync& completer) {
  zx::result value = ReadConfig(request->address, request->offset, sizeof(uint16_t));
  if (value.is_error()) {
    completer.buffer(arena).ReplyError(value.status_value());
    return;
  }
  completer.buffer(arena).ReplySuccess(static_cast<uint16_t>(value.value()));
}

void BrcmstbPcie::Read32(Read32RequestView request, fdf::Arena& arena,
                         Read32Completer::Sync& completer) {
  zx::result value = ReadConfig(request->address, request->offset, sizeof(uint32_t));
  if (value.is_error()) {
    completer.buffer(arena).ReplyError(value.status_value());
    return;
  }
  completer.buffer(arena).ReplySuccess(value.value());
}

void BrcmstbPcie::Write8(Write8RequestView request, fdf::Arena& arena,
                         Write8Completer::Sync& completer) {
  completer.buffer(arena).Reply(
      WriteConfig(request->address, request->offset, sizeof(uint8_t), request->value));
}

void BrcmstbPcie::Write16(Write16RequestView request, fdf::Arena& arena,
                          Write16Completer::Sync& completer) {
  completer.buffer(arena).Reply(
      WriteConfig(request->address, request->offset, sizeof(uint16_t), request->value));
}

void BrcmstbPcie::Write32(Write32RequestView request, fdf::Arena& arena,
                          Write32Completer::Sync& completer) {
  completer.buffer(arena).Reply(
      WriteConfig(request->address, request->offset, sizeof(uint32_t), request->value));
}

}  // namespace brcmstb_pcie

// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/pci/drivers/brcmstb-pcie/brcmstb-pcie.h"

#include <lib/driver/testing/cpp/scoped_global_logger.h>
#include <lib/zx/vmo.h>

#include <string>
#include <utility>
#include <vector>

#include <gtest/gtest.h>

#include "src/devices/pci/drivers/brcmstb-pcie/registers.h"

namespace brcmstb_pcie {
namespace {

// The error paths log through the driver logger, which needs a global instance.
class LoggingTest : public ::testing::Test {
 private:
  fdf_testing::ScopedGlobalLogger logger_;
};

using ParseMetadataTest = LoggingTest;
using SetOutboundWindowTest = LoggingTest;
using SetInboundWindowTest = LoggingTest;
using FindBarWindowTest = LoggingTest;

using fuchsia_driver_metadata::DictionaryEntry;
using fuchsia_driver_metadata::DictionaryValue;

// The `ranges` of pcie@1000120000 in the Raspberry Pi 5 devicetree.
const std::vector<int64_t> kRanges = {
    0x0200'0000, 0x0,           0x1f'0000'0000, 0xffff'fffc,
    0x4300'0000, 0x4'0000'0000, 0x1c'0000'0000, 0x3'0000'0000,
};
// The `dma-ranges` of pcie@1000120000 in the Raspberry Pi 5 devicetree.
const std::vector<int64_t> kDmaRanges = {
    0x0200'0000,    0x0,         0x1f'0000'0000, 0x40'0000,      0x4300'0000, 0x10'0000'0000, 0x0,
    0x10'0000'0000, 0x0300'0000, 0xff'ffff'f000, 0x10'0013'0000, 0x1000,
};

constexpr Range kMem32Window = {
    .space = AddressSpace::kMemory32,
    .prefetchable = false,
    .pci_base = 0x0,
    .cpu_base = 0x1f'0000'0000,
    .size = 0xffff'fffc,
};
constexpr Range kMem64Window = {
    .space = AddressSpace::kMemory64,
    .prefetchable = true,
    .pci_base = 0x4'0000'0000,
    .cpu_base = 0x1c'0000'0000,
    .size = 0x3'0000'0000,
};
constexpr Range kRamWindow = {
    .space = AddressSpace::kMemory64,
    .prefetchable = true,
    .pci_base = 0x10'0000'0000,
    .cpu_base = 0x0,
    .size = 0x10'0000'0000,
};

fuchsia_driver_metadata::Dictionary Dictionary(std::vector<DictionaryEntry> entries) {
  fuchsia_driver_metadata::Dictionary dictionary;
  dictionary.entries() = std::move(entries);
  return dictionary;
}

DictionaryEntry Cells(std::string key, std::vector<int64_t> cells) {
  return DictionaryEntry(std::move(key), DictionaryValue::WithInt64Vec(std::move(cells)));
}

// Returns zeroed registers of the size of the controller's.
fdf::MmioBuffer Registers() {
  constexpr size_t kSize = 0x9310;
  zx::vmo vmo;
  EXPECT_EQ(zx::vmo::create(kSize, 0, &vmo), ZX_OK);
  zx::result mmio = fdf::MmioBuffer::Create(0, kSize, std::move(vmo), ZX_CACHE_POLICY_CACHED);
  EXPECT_TRUE(mmio.is_ok()) << mmio.status_string();
  return std::move(mmio.value());
}

TEST_F(ParseMetadataTest, Bcm2712Pcie2) {
  zx::result metadata = ParseMetadata(Dictionary({
      Cells(kRangesKey, kRanges),
      Cells(kDmaRangesKey, kDmaRanges),
      DictionaryEntry(kMaxLinkSpeedKey, DictionaryValue::WithInt64(2)),
  }));
  ASSERT_TRUE(metadata.is_ok()) << metadata.status_string();
  EXPECT_EQ(metadata->ranges, (std::vector<Range>{kMem32Window, kMem64Window}));
  EXPECT_EQ(metadata->dma_ranges, (std::vector<Range>{
                                      {
                                          .space = AddressSpace::kMemory32,
                                          .prefetchable = false,
                                          .pci_base = 0x0,
                                          .cpu_base = 0x1f'0000'0000,
                                          .size = 0x40'0000,
                                      },
                                      kRamWindow,
                                      {
                                          .space = AddressSpace::kMemory64,
                                          .prefetchable = false,
                                          .pci_base = 0xff'ffff'f000,
                                          .cpu_base = 0x10'0013'0000,
                                          .size = 0x1000,
                                      },
                                  }));
  EXPECT_EQ(metadata->max_link_speed, 2u);
}

TEST_F(ParseMetadataTest, NoMaxLinkSpeed) {
  zx::result metadata =
      ParseMetadata(Dictionary({Cells(kRangesKey, kRanges), Cells(kDmaRangesKey, kDmaRanges)}));
  ASSERT_TRUE(metadata.is_ok()) << metadata.status_string();
  EXPECT_EQ(metadata->max_link_speed, std::nullopt);
}

TEST_F(ParseMetadataTest, Missing) {
  EXPECT_EQ(ParseMetadata(Dictionary({Cells(kRangesKey, kRanges)})).status_value(),
            ZX_ERR_NOT_FOUND);
  EXPECT_EQ(ParseMetadata(Dictionary({Cells(kDmaRangesKey, kDmaRanges)})).status_value(),
            ZX_ERR_NOT_FOUND);
  EXPECT_EQ(ParseMetadata(fuchsia_driver_metadata::Dictionary()).status_value(), ZX_ERR_NOT_FOUND);
}

TEST_F(ParseMetadataTest, Invalid) {
  const DictionaryEntry dma_ranges = Cells(kDmaRangesKey, kDmaRanges);
  // Not groups of four.
  EXPECT_EQ(ParseMetadata(Dictionary({Cells(kRangesKey, {0x0200'0000, 0, 0}), dma_ranges}))
                .status_value(),
            ZX_ERR_INVALID_ARGS);
  // Empty window.
  EXPECT_EQ(ParseMetadata(Dictionary({Cells(kRangesKey, {0x0200'0000, 0, 0, 0}), dma_ranges}))
                .status_value(),
            ZX_ERR_INVALID_ARGS);
  // Window past the end of the address space.
  EXPECT_EQ(
      ParseMetadata(Dictionary({Cells(kRangesKey, {0x0200'0000, 0, -0x1000, 0x2000}), dma_ranges}))
          .status_value(),
      ZX_ERR_INVALID_ARGS);
  // Not a list of integers.
  EXPECT_EQ(ParseMetadata(Dictionary({DictionaryEntry(kRangesKey, DictionaryValue::WithStr("x")),
                                      dma_ranges}))
                .status_value(),
            ZX_ERR_INVALID_ARGS);
  // Not a link speed.
  EXPECT_EQ(
      ParseMetadata(Dictionary({Cells(kRangesKey, kRanges), dma_ranges,
                                DictionaryEntry(kMaxLinkSpeedKey, DictionaryValue::WithInt64(0))}))
          .status_value(),
      ZX_ERR_INVALID_ARGS);
}

TEST(EncodeInboundWindowSizeTest, Sizes) {
  EXPECT_EQ(EncodeInboundWindowSize(0x1000), 0x1cu);
  EXPECT_EQ(EncodeInboundWindowSize(0x8000), 0x1fu);
  EXPECT_EQ(EncodeInboundWindowSize(0x1'0000), 0x1u);
  EXPECT_EQ(EncodeInboundWindowSize(0x40'0000), 0x7u);
  EXPECT_EQ(EncodeInboundWindowSize(0x10'0000'0000), 0x15u);
  // Unsupported.
  EXPECT_EQ(EncodeInboundWindowSize(0), 0u);
  EXPECT_EQ(EncodeInboundWindowSize(0x800), 0u);
  EXPECT_EQ(EncodeInboundWindowSize(0x20'0000'0000), 0u);
  EXPECT_EQ(EncodeInboundWindowSize(0x3000), 0u);
}

TEST_F(SetOutboundWindowTest, Bcm2712Pcie2) {
  fdf::MmioBuffer mmio = Registers();
  ASSERT_TRUE(SetOutboundWindow(mmio, 0, kMem32Window).is_ok());
  ASSERT_TRUE(SetOutboundWindow(mmio, 1, kMem64Window).is_ok());

  EXPECT_EQ(CpuToPcieMemWinLo::Get(0).ReadFrom(&mmio).reg_value(), 0x0u);
  EXPECT_EQ(CpuToPcieMemWinHi::Get(0).ReadFrom(&mmio).reg_value(), 0x0u);
  // CPU 0x1f_0000_0000 to 0x1f_ffff_fffb: MiB 0x1f000 to 0x1ffff.
  auto base_limit = CpuToPcieMemWinBaseLimit::Get(0).ReadFrom(&mmio);
  EXPECT_EQ(base_limit.base_mb(), 0x000u);
  EXPECT_EQ(base_limit.limit_mb(), 0xfffu);
  EXPECT_EQ(CpuToPcieMemWinBaseHi::Get(0).ReadFrom(&mmio).base_mb(), 0x1fu);
  EXPECT_EQ(CpuToPcieMemWinLimitHi::Get(0).ReadFrom(&mmio).limit_mb(), 0x1fu);

  EXPECT_EQ(CpuToPcieMemWinLo::Get(1).ReadFrom(&mmio).reg_value(), 0x0u);
  EXPECT_EQ(CpuToPcieMemWinHi::Get(1).ReadFrom(&mmio).reg_value(), 0x4u);
  // CPU 0x1c_0000_0000 to 0x1e_ffff_ffff: MiB 0x1c000 to 0x1efff.
  base_limit = CpuToPcieMemWinBaseLimit::Get(1).ReadFrom(&mmio);
  EXPECT_EQ(base_limit.base_mb(), 0x000u);
  EXPECT_EQ(base_limit.limit_mb(), 0xfffu);
  EXPECT_EQ(CpuToPcieMemWinBaseHi::Get(1).ReadFrom(&mmio).base_mb(), 0x1cu);
  EXPECT_EQ(CpuToPcieMemWinLimitHi::Get(1).ReadFrom(&mmio).limit_mb(), 0x1eu);
}

TEST_F(SetOutboundWindowTest, Unsupported) {
  fdf::MmioBuffer mmio = Registers();
  EXPECT_EQ(SetOutboundWindow(mmio, kOutboundWindowCount, kMem32Window).status_value(),
            ZX_ERR_OUT_OF_RANGE);
  Range unaligned = kMem32Window;
  unaligned.cpu_base += 0x1000;
  EXPECT_EQ(SetOutboundWindow(mmio, 0, unaligned).status_value(), ZX_ERR_NOT_SUPPORTED);
  Range too_high = kMem32Window;
  too_high.cpu_base = 0x100'0000'0000;
  EXPECT_EQ(SetOutboundWindow(mmio, 0, too_high).status_value(), ZX_ERR_NOT_SUPPORTED);
}

TEST_F(SetInboundWindowTest, Bcm2712Pcie2) {
  fdf::MmioBuffer mmio = Registers();
  ASSERT_TRUE(SetInboundWindow(mmio, 2, kRamWindow).is_ok());
  ASSERT_TRUE(SetInboundWindow(mmio, 4,
                               {
                                   .space = AddressSpace::kMemory64,
                                   .prefetchable = false,
                                   .pci_base = 0xff'ffff'f000,
                                   .cpu_base = 0x10'0013'0000,
                                   .size = 0x1000,
                               })
                  .is_ok());

  auto bar = RcBarConfigLo::Get(2).ReadFrom(&mmio);
  EXPECT_EQ(bar.address(), 0x0u);
  EXPECT_EQ(bar.size(), 0x15u);
  EXPECT_EQ(RcBarConfigHi::Get(2).ReadFrom(&mmio).reg_value(), 0x10u);
  auto remap = UbusBarConfigRemapLo::Get(2).ReadFrom(&mmio);
  EXPECT_EQ(remap.address(), 0x0u);
  EXPECT_TRUE(remap.access_en());
  EXPECT_EQ(UbusBarConfigRemapHi::Get(2).ReadFrom(&mmio).reg_value(), 0x0u);

  // The windows from 4 are in another register block.
  EXPECT_EQ(RcBarConfigLo::Get(4).addr(), 0x40d4u);
  bar = RcBarConfigLo::Get(4).ReadFrom(&mmio);
  EXPECT_EQ(bar.address(), 0xffff'f000u);
  EXPECT_EQ(bar.size(), 0x1cu);
  EXPECT_EQ(RcBarConfigHi::Get(4).ReadFrom(&mmio).reg_value(), 0xffu);
  remap = UbusBarConfigRemapLo::Get(4).ReadFrom(&mmio);
  EXPECT_EQ(remap.address(), 0x0013'0000u);
  EXPECT_TRUE(remap.access_en());
  EXPECT_EQ(UbusBarConfigRemapHi::Get(4).ReadFrom(&mmio).reg_value(), 0x10u);
}

TEST_F(SetInboundWindowTest, Unsupported) {
  fdf::MmioBuffer mmio = Registers();
  EXPECT_EQ(SetInboundWindow(mmio, 0, kRamWindow).status_value(), ZX_ERR_OUT_OF_RANGE);
  EXPECT_EQ(SetInboundWindow(mmio, kInboundWindowCount + 1, kRamWindow).status_value(),
            ZX_ERR_OUT_OF_RANGE);
  Range not_power_of_two = kRamWindow;
  not_power_of_two.size = 0x3000;
  EXPECT_EQ(SetInboundWindow(mmio, 1, not_power_of_two).status_value(), ZX_ERR_NOT_SUPPORTED);
  Range unaligned = kRamWindow;
  unaligned.pci_base = 0x8'0000'0000;
  EXPECT_EQ(SetInboundWindow(mmio, 1, unaligned).status_value(), ZX_ERR_NOT_SUPPORTED);
}

// The window of the root port for kMem32Window, at the granularity of the root port's windows.
constexpr Range kBarWindow = {
    .space = AddressSpace::kMemory32,
    .prefetchable = false,
    .pci_base = 0x0,
    .cpu_base = 0x1f'0000'0000,
    .size = 0xfff0'0000,
};

TEST_F(FindBarWindowTest, Bcm2712Pcie2) {
  zx::result window = FindBarWindow({kMem64Window, kMem32Window});
  ASSERT_TRUE(window.is_ok()) << window.status_string();
  EXPECT_EQ(window.value(), kBarWindow);
}

TEST_F(FindBarWindowTest, Unaligned) {
  Range unaligned = kMem32Window;
  unaligned.pci_base = 0x8'0000;
  unaligned.cpu_base += 0x8'0000;
  zx::result window = FindBarWindow({unaligned});
  ASSERT_TRUE(window.is_ok()) << window.status_string();
  EXPECT_EQ(window.value(), (Range{
                                .space = AddressSpace::kMemory32,
                                .prefetchable = false,
                                .pci_base = 0x10'0000,
                                .cpu_base = 0x1f'0010'0000,
                                .size = 0xfff0'0000,
                            }));
}

TEST_F(FindBarWindowTest, Missing) {
  EXPECT_EQ(FindBarWindow({kMem64Window}).status_value(), ZX_ERR_NOT_FOUND);
  Range prefetchable = kMem32Window;
  prefetchable.prefetchable = true;
  EXPECT_EQ(FindBarWindow({prefetchable}).status_value(), ZX_ERR_NOT_FOUND);
}

TEST_F(FindBarWindowTest, Unsupported) {
  // The lower half of the CPU addresses isn't the PCI address.
  Range translated = kMem32Window;
  translated.cpu_base = 0x1f'8000'0000;
  EXPECT_EQ(FindBarWindow({translated}).status_value(), ZX_ERR_NOT_SUPPORTED);
  // Above 4 GiB.
  Range high = kMem32Window;
  high.pci_base = 0xff00'0000;
  high.cpu_base = 0x1f'ff00'0000;
  high.size = 0x200'0000;
  EXPECT_EQ(FindBarWindow({high}).status_value(), ZX_ERR_NOT_SUPPORTED);
  // Smaller than a window of the root port.
  Range small = kMem32Window;
  small.size = 0x8'0000;
  EXPECT_EQ(FindBarWindow({small}).status_value(), ZX_ERR_NOT_SUPPORTED);
}

TEST(PciToCpuTest, Translates) {
  zx::result cpu = PciToCpu(kBarWindow, 0x0, kBarWindow.size);
  ASSERT_TRUE(cpu.is_ok()) << cpu.status_string();
  EXPECT_EQ(cpu.value(), 0x1f'0000'0000u);
  cpu = PciToCpu(kBarWindow, 0x40'0000, 0x1'0000);
  ASSERT_TRUE(cpu.is_ok()) << cpu.status_string();
  EXPECT_EQ(cpu.value(), 0x1f'0040'0000u);
}

TEST(PciToCpuTest, OutOfRange) {
  EXPECT_EQ(PciToCpu(kBarWindow, 0xfff0'0000, 0x1000).status_value(), ZX_ERR_OUT_OF_RANGE);
  EXPECT_EQ(PciToCpu(kBarWindow, 0xffef'f000, 0x2000).status_value(), ZX_ERR_OUT_OF_RANGE);
  EXPECT_EQ(PciToCpu(kBarWindow, 0x0, kBarWindow.size + 1).status_value(), ZX_ERR_OUT_OF_RANGE);
  Range high = kBarWindow;
  high.pci_base = 0x10'0000;
  EXPECT_EQ(PciToCpu(high, 0x0, 0x1000).status_value(), ZX_ERR_OUT_OF_RANGE);
}

TEST(ConfigureRootPortTest, Bcm2712Pcie2) {
  fdf::MmioBuffer mmio = Registers();
  ConfigureRootPort(mmio, kBarWindow);

  auto bus_numbers = RootPortBusNumbers::Get().ReadFrom(&mmio);
  EXPECT_EQ(bus_numbers.primary_bus(), 0u);
  EXPECT_EQ(bus_numbers.secondary_bus(), 1u);
  EXPECT_EQ(bus_numbers.subordinate_bus(), 1u);

  // PCI 0x0 to 0xffef_ffff.
  auto memory = RootPortMemoryBaseLimit::Get().ReadFrom(&mmio);
  EXPECT_EQ(memory.base(), 0x000u);
  EXPECT_EQ(memory.limit(), 0xffeu);

  // The other windows have a base above the limit.
  auto io = RootPortIoBaseLimit::Get().ReadFrom(&mmio);
  EXPECT_GT(io.base(), io.limit());
  EXPECT_EQ(RootPortIoBaseLimitUpper::Get().ReadFrom(&mmio).reg_value(), 0u);
  auto prefetchable = RootPortPrefetchableBaseLimit::Get().ReadFrom(&mmio);
  EXPECT_GT(prefetchable.base(), prefetchable.limit());
  EXPECT_EQ(RootPortPrefetchableBaseUpper::Get().ReadFrom(&mmio).reg_value(), 0u);
  EXPECT_EQ(RootPortPrefetchableLimitUpper::Get().ReadFrom(&mmio).reg_value(), 0u);
}

}  // namespace
}  // namespace brcmstb_pcie

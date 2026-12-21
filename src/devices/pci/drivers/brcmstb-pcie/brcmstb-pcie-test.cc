// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/pci/drivers/brcmstb-pcie/brcmstb-pcie.h"

#include <lib/driver/testing/cpp/scoped_global_logger.h>
#include <lib/zx/interrupt.h>
#include <lib/zx/vmo.h>
#include <zircon/syscalls.h>

#include <optional>
#include <string>
#include <utility>
#include <vector>

#include <gtest/gtest.h>

#include "src/devices/pci/drivers/brcmstb-pcie/mip.h"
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

// The MSI address of mip0, the MIP of pcie@1000120000, in the Raspberry Pi 5 devicetree.
constexpr int64_t kMipAddress = 0xff'ffff'f000;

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
      DictionaryEntry(kMsiAddressKey, DictionaryValue::WithInt64(kMipAddress)),
      DictionaryEntry(kMsiOffsetKey, DictionaryValue::WithInt64(0)),
      DictionaryEntry(kMsiCountKey, DictionaryValue::WithInt64(64)),
      DictionaryEntry(kMsiInterruptKey, DictionaryValue::WithInt64(32 + 128)),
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
  EXPECT_EQ(metadata->msi,
            (MsiMetadata{.address = kMipAddress, .offset = 0, .count = 64, .interrupt = 32 + 128}));
}

TEST_F(ParseMetadataTest, NoMaxLinkSpeedOrMsis) {
  zx::result metadata =
      ParseMetadata(Dictionary({Cells(kRangesKey, kRanges), Cells(kDmaRangesKey, kDmaRanges)}));
  ASSERT_TRUE(metadata.is_ok()) << metadata.status_string();
  EXPECT_EQ(metadata->max_link_speed, std::nullopt);
  EXPECT_EQ(metadata->msi, std::nullopt);
}

TEST_F(ParseMetadataTest, InvalidMsis) {
  // As mip1, the MIP of PCIe1: GIC SPI 247, after its offset.
  static constexpr int64_t kMip1Interrupt = 32 + 247 + 8;
  auto parse = [](int64_t offset, std::optional<int64_t> count,
                  std::optional<int64_t> interrupt = int64_t{kMip1Interrupt}) {
    std::vector<DictionaryEntry> entries = {
        Cells(kRangesKey, kRanges),
        Cells(kDmaRangesKey, kDmaRanges),
        DictionaryEntry(kMsiAddressKey, DictionaryValue::WithInt64(kMipAddress)),
        DictionaryEntry(kMsiOffsetKey, DictionaryValue::WithInt64(offset)),
    };
    if (count) {
      entries.emplace_back(kMsiCountKey, DictionaryValue::WithInt64(*count));
    }
    if (interrupt) {
      entries.emplace_back(kMsiInterruptKey, DictionaryValue::WithInt64(*interrupt));
    }
    return ParseMetadata(Dictionary(std::move(entries))).status_value();
  };
  EXPECT_EQ(parse(8, 8), ZX_OK);
  EXPECT_EQ(parse(8, std::nullopt), ZX_ERR_NOT_FOUND);
  EXPECT_EQ(parse(8, 8, std::nullopt), ZX_ERR_NOT_FOUND);
  EXPECT_EQ(parse(0, 0), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(parse(-1, 8), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(parse(8, 57), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(parse(0, 65), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(parse(8, 8, -1), ZX_ERR_INVALID_ARGS);
  // The last MSI's interrupt would overflow.
  EXPECT_EQ(parse(8, 8, int64_t{0xffff'fffa}), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(parse(8, 8, int64_t{0xffff'fff8}), ZX_OK);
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

// A MIP with registers that the test can read.
struct TestMip {
  // A MIP with `count` MSIs from `offset`.
  explicit TestMip(uint32_t count = kMipMsiCount, uint32_t offset = 0) {
    constexpr size_t kSize = 0xc0;
    zx::vmo vmo;
    EXPECT_EQ(zx::vmo::create(kSize, 0, &vmo), ZX_OK);
    zx::vmo dup;
    EXPECT_EQ(vmo.duplicate(ZX_RIGHT_SAME_RIGHTS, &dup), ZX_OK);
    zx::result mip_mmio = fdf::MmioBuffer::Create(0, kSize, std::move(vmo), ZX_CACHE_POLICY_CACHED);
    zx::result test_mmio =
        fdf::MmioBuffer::Create(0, kSize, std::move(dup), ZX_CACHE_POLICY_CACHED);
    EXPECT_TRUE(mip_mmio.is_ok() && test_mmio.is_ok());
    registers.emplace(std::move(test_mmio.value()));

    std::vector<zx::interrupt> interrupts(count);
    for (zx::interrupt& interrupt : interrupts) {
      EXPECT_EQ(zx::interrupt::create(zx::resource(), 0, ZX_INTERRUPT_VIRTUAL, &interrupt), ZX_OK);
      koids.push_back(Koid(interrupt));
    }
    mip.emplace(std::move(mip_mmio.value()), std::move(interrupts), kMipAddress, offset);
  }

  static zx_koid_t Koid(const zx::interrupt& interrupt) {
    zx_info_handle_basic_t info{};
    EXPECT_EQ(interrupt.get_info(ZX_INFO_HANDLE_BASIC, &info, sizeof(info), nullptr, nullptr),
              ZX_OK);
    return info.koid;
  }

  std::optional<fdf::MmioBuffer> registers;
  std::optional<Mip> mip;
  // The koids of the interrupts of the MSIs.
  std::vector<zx_koid_t> koids;
};

TEST(MipTest, Init) {
  TestMip test;
  for (uint32_t index = 0; index < 2; index++) {
    MipHostMask::Get(index).FromValue(0xffff'ffff).WriteTo(&*test.registers);
  }
  test.mip->Init();
  // All the MSIs go to the host, as edges.
  for (uint32_t index = 0; index < 2; index++) {
    EXPECT_EQ(MipHostMask::Get(index).ReadFrom(&*test.registers).msis(), 0u) << index;
    EXPECT_EQ(MipVpuMask::Get(index).ReadFrom(&*test.registers).msis(), 0xffff'ffffu) << index;
    EXPECT_EQ(MipHostEdge::Get(index).ReadFrom(&*test.registers).msis(), 0xffff'ffffu) << index;
  }
}

TEST(MipTest, Allocate) {
  TestMip test;
  Mip& mip = *test.mip;
  // RP1 has 61 MSI-X vectors, which the PCI bus driver rounds up.
  EXPECT_EQ(mip.Allocate(64).value(), 0u);
  EXPECT_EQ(mip.Allocate(1).status_value(), ZX_ERR_NO_RESOURCES);
  mip.Free(0, 64);

  EXPECT_EQ(mip.Allocate(2).value(), 0u);
  EXPECT_EQ(mip.Allocate(1).value(), 2u);
  // Aligned to their number.
  EXPECT_EQ(mip.Allocate(2).value(), 4u);
  EXPECT_EQ(mip.Allocate(4).value(), 8u);
  EXPECT_EQ(mip.Allocate(1).value(), 3u);
  mip.Free(4, 2);
  EXPECT_EQ(mip.Allocate(2).value(), 4u);

  EXPECT_EQ(mip.Allocate(0).status_value(), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(mip.Allocate(3).status_value(), ZX_ERR_INVALID_ARGS);
  EXPECT_EQ(mip.Allocate(64).status_value(), ZX_ERR_NO_RESOURCES);
  EXPECT_EQ(mip.Allocate(128).status_value(), ZX_ERR_NO_RESOURCES);
}

TEST(MipTest, AllocateAlignsData) {
  TestMip test(/*count=*/8, /*offset=*/2);
  Mip& mip = *test.mip;
  // MSI 2 has data 4.
  EXPECT_EQ(mip.Allocate(4).value(), 2u);
  EXPECT_EQ(mip.data(2), 4u);
  EXPECT_EQ(mip.Allocate(2).value(), 0u);
  EXPECT_EQ(mip.Allocate(2).value(), 6u);
  EXPECT_EQ(mip.Allocate(1).status_value(), ZX_ERR_NO_RESOURCES);
  EXPECT_EQ(mip.address(), static_cast<uint64_t>(kMipAddress));
}

TEST(MipTest, GetInterrupt) {
  TestMip test;
  for (uint32_t msi : {0u, 63u}) {
    zx::result interrupt = test.mip->GetInterrupt(msi);
    ASSERT_TRUE(interrupt.is_ok()) << interrupt.status_string();
    EXPECT_EQ(TestMip::Koid(interrupt.value()), test.koids[msi]);
  }
  EXPECT_EQ(test.mip->GetInterrupt(64).status_value(), ZX_ERR_OUT_OF_RANGE);
}

TEST(SetMsixEntryTest, SetsAndUnmasks) {
  constexpr size_t kSize = 0x4000;
  // Not page aligned.
  constexpr uint64_t kTableOffset = 0x1ff0;
  zx::vmo vmo;
  ASSERT_EQ(zx::vmo::create(kSize, 0, &vmo), ZX_OK);
  zx::vmo table;
  ASSERT_EQ(vmo.duplicate(ZX_RIGHT_SAME_RIGHTS, &table), ZX_OK);
  zx::result mmio = fdf::MmioBuffer::Create(0, kSize, std::move(vmo), ZX_CACHE_POLICY_CACHED);
  ASSERT_TRUE(mmio.is_ok()) << mmio.status_string();
  auto entry = [&](uint32_t index) {
    return mmio->View(kTableOffset + index * kMsixEntrySize, kMsixEntrySize);
  };
  // The vectors are masked after reset.
  for (uint32_t index = 0; index < 4; index++) {
    fdf::MmioView view = entry(index);
    MsixVectorControl::Get().FromValue(0).set_masked(true).WriteTo(&view);
  }

  ASSERT_TRUE(
      SetMsixEntry(std::move(table), kTableOffset, 2, kMipAddress, 0x22, ZX_CACHE_POLICY_CACHED)
          .is_ok());

  fdf::MmioView set = entry(2);
  EXPECT_EQ(MsixMessageAddress::Get().ReadFrom(&set).address(), 0xffff'f000u);
  EXPECT_EQ(MsixMessageUpperAddress::Get().ReadFrom(&set).address(), 0xffu);
  EXPECT_EQ(MsixMessageData::Get().ReadFrom(&set).data(), 0x22u);
  EXPECT_FALSE(MsixVectorControl::Get().ReadFrom(&set).masked());
  for (uint32_t index : {1u, 3u}) {
    fdf::MmioView other = entry(index);
    EXPECT_EQ(MsixMessageAddress::Get().ReadFrom(&other).address(), 0u) << index;
    EXPECT_EQ(MsixMessageData::Get().ReadFrom(&other).data(), 0u) << index;
    EXPECT_TRUE(MsixVectorControl::Get().ReadFrom(&other).masked()) << index;
  }
}

TEST(SetMsixEntryTest, Invalid) {
  EXPECT_EQ(SetMsixEntry(zx::vmo(), 0, 0, kMipAddress, 0, ZX_CACHE_POLICY_CACHED).status_value(),
            ZX_ERR_INVALID_ARGS);
  zx::vmo vmo;
  ASSERT_EQ(zx::vmo::create(zx_system_get_page_size(), 0, &vmo), ZX_OK);
  // Past the end of the VMO.
  EXPECT_EQ(SetMsixEntry(std::move(vmo), 0, zx_system_get_page_size() / kMsixEntrySize, kMipAddress,
                         0, ZX_CACHE_POLICY_CACHED)
                .status_value(),
            ZX_ERR_OUT_OF_RANGE);
}

}  // namespace
}  // namespace brcmstb_pcie

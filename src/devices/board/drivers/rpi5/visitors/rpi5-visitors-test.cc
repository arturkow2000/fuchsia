// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// Walks the devicetrees that the Raspberry Pi firmware passes (testdata/README.md) with the board
// driver's visitors, and checks what the board would publish.

#include "src/devices/board/drivers/rpi5/visitors/rpi5-visitors.h"

#include <fidl/fuchsia.boot.metadata/cpp/fidl.h>
#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <fidl/fuchsia.hardware.clockimpl/cpp/fidl.h>
#include <fidl/fuchsia.hardware.pinimpl/cpp/fidl.h>
#include <fidl/fuchsia.hardware.platform.bus/cpp/fidl.h>
#include <fidl/fuchsia.hardware.reset/cpp/fidl.h>
#include <lib/driver/component/cpp/composite_node_spec.h>
#include <lib/driver/component/cpp/node_add_args.h>
#include <lib/driver/devicetree/manager/manager-test-helper.h>
#include <lib/driver/devicetree/manager/manager.h>
#include <lib/driver/devicetree/manager/publisher-host.h>

#include <algorithm>
#include <cstdint>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <tuple>
#include <vector>

#include <bind/fuchsia/cpp/bind.h>
#include <gtest/gtest.h>

#ifndef TEST_DATA_DIR
#error TEST_DATA_DIR must be defined
#endif

namespace rpi5_dt {
namespace {

namespace fpbus = fuchsia_hardware_platform_bus;
namespace fclockimpl = fuchsia_hardware_clockimpl;
namespace fmetadata = fuchsia_driver_metadata;
namespace fpinimpl = fuchsia_hardware_pinimpl;
namespace freset = fuchsia_hardware_reset;

constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";

// The `phys.hi` cells of the PCI windows: 32-bit memory, 64-bit memory, and prefetchable 64-bit
// memory.
constexpr int64_t kPciMem32 = 0x0200'0000;
constexpr int64_t kPciMem64 = 0x0300'0000;
constexpr int64_t kPciMem64Prefetchable = 0x4300'0000;

struct Board {
  const char* dtb;
  // The `compatible` of the main pin controller, which tells the stepping.
  const char* pinctrl;
  std::vector<int64_t> aon_bank_widths;
};

std::ostream& operator<<(std::ostream& os, const Board& board) { return os << board.dtb; }

class Rpi5VisitorsTest : public fdf_devicetree::testing::ManagerTestHelper,
                         public ::testing::TestWithParam<Board> {
 public:
  Rpi5VisitorsTest() : ManagerTestHelper(fdf_devicetree::testing::CreateTestPublisher()) {}

  void SetUp() override {
    std::string path = std::string(TEST_DATA_DIR) + "/" + GetParam().dtb + ".dtb";
    fdf_devicetree::Manager manager(fdf_devicetree::testing::LoadTestBlob(path.c_str()));
    Rpi5Visitors visitors;
    ASSERT_TRUE(manager.Walk(visitors).is_ok());
    ASSERT_TRUE(DoPublish(manager).is_ok());
  }

  fdf_devicetree::PublisherHost& publisher() {
    return *static_cast<fdf_devicetree::PublisherHost*>(ManagerTestHelper::publisher());
  }

  // Returns the platform bus node named `name`, or null.
  const fpbus::Node* PbusNode(std::string_view name) {
    const std::vector<fpbus::Node>& nodes = publisher().GetPbusNodes();
    auto it = std::ranges::find_if(nodes, [name](const fpbus::Node& node) {
      return node.name().has_value() && *node.name() == name;
    });
    return it == nodes.end() ? nullptr : &*it;
  }

  // Returns the composite node spec named `name`, or null.
  const fuchsia_driver_framework::CompositeNodeSpec* CompositeSpec(std::string_view name) {
    const std::vector<fuchsia_driver_framework::CompositeNodeSpec>& specs =
        publisher().GetCompositeNodeSpecs();
    auto it = std::ranges::find_if(specs, [name](const auto& spec) {
      return spec.name().has_value() && *spec.name() == name;
    });
    return it == specs.end() ? nullptr : &*it;
  }

  // Returns whether anything named `name` is published.
  bool IsPublished(std::string_view name) {
    const std::vector<fdf_devicetree::BoardChildNode>& children = publisher().GetBoardChildNodes();
    return PbusNode(name) != nullptr || CompositeSpec(name) != nullptr ||
           std::ranges::any_of(children, [name](const auto& child) { return child.name == name; });
  }
};

// Returns the metadata `id` of `node`, decoded as `FidlType`.
template <typename FidlType>
std::optional<FidlType> GetMetadata(const fpbus::Node& node, std::string_view id) {
  if (!node.metadata().has_value()) {
    return std::nullopt;
  }
  for (const fpbus::Metadata& metadata : *node.metadata()) {
    if (metadata.id() == id && metadata.data().has_value()) {
      fit::result decoded = fidl::Unpersist<FidlType>(*metadata.data());
      if (decoded.is_error()) {
        ADD_FAILURE() << "Failed to decode " << id << ": " << decoded.error_value();
        return std::nullopt;
      }
      return std::move(decoded.value());
    }
  }
  return std::nullopt;
}

// Returns the dictionary entry `key`, or null.
const fmetadata::DictionaryValue* Lookup(const fmetadata::Dictionary& dictionary,
                                         std::string_view key) {
  if (!dictionary.entries().has_value()) {
    return nullptr;
  }
  for (const fmetadata::DictionaryEntry& entry : *dictionary.entries()) {
    if (entry.key() == key) {
      return &entry.value();
    }
  }
  return nullptr;
}

const fpinimpl::Pin* FindPin(const fpinimpl::Metadata& metadata, std::string_view name) {
  if (!metadata.pins().has_value()) {
    return nullptr;
  }
  auto it = std::ranges::find_if(*metadata.pins(), [name](const fpinimpl::Pin& pin) {
    return pin.name().has_value() && *pin.name() == name;
  });
  return it == metadata.pins()->end() ? nullptr : &*it;
}

std::vector<uint64_t> MmioBases(const fpbus::Node& node) {
  std::vector<uint64_t> bases;
  for (const fpbus::Mmio& mmio : node.mmio().value_or(std::vector<fpbus::Mmio>{})) {
    bases.push_back(mmio.base().value_or(0));
  }
  return bases;
}

TEST_P(Rpi5VisitorsTest, Gpio) {
  const fpbus::Node* gpio = PbusNode("gpio-7d508500");
  ASSERT_NE(gpio, nullptr);
  // The GPIO registers, then those of its pin controller.
  EXPECT_EQ(MmioBases(*gpio), (std::vector<uint64_t>{0x10'7d50'8500, 0x10'7d50'4100}));

  std::optional dictionary = GetMetadata<fmetadata::Dictionary>(*gpio, kDictionaryMetadataId);
  ASSERT_TRUE(dictionary.has_value());
  const fmetadata::DictionaryValue* pinctrl = Lookup(*dictionary, "pinctrl-compatible");
  ASSERT_NE(pinctrl, nullptr);
  EXPECT_EQ(pinctrl->str().value(), GetParam().pinctrl);
  const fmetadata::DictionaryValue* widths = Lookup(*dictionary, "gpio-bank-widths");
  ASSERT_NE(widths, nullptr);
  EXPECT_EQ(widths->int64_vec().value(), (std::vector<int64_t>{32, 4}));

  std::optional pins =
      GetMetadata<fpinimpl::Metadata>(*gpio, fpinimpl::Metadata::kSerializableName);
  ASSERT_TRUE(pins.has_value());
  EXPECT_EQ(pins->controller_id(), gpio->instance_id());
}

TEST_P(Rpi5VisitorsTest, GpioAon) {
  const fpbus::Node* gpio = PbusNode("gpio-7d517c00");
  ASSERT_NE(gpio, nullptr);
  EXPECT_EQ(MmioBases(*gpio), (std::vector<uint64_t>{0x10'7d51'7c00, 0x10'7d51'0700}));

  std::optional dictionary = GetMetadata<fmetadata::Dictionary>(*gpio, kDictionaryMetadataId);
  ASSERT_TRUE(dictionary.has_value());
  const fmetadata::DictionaryValue* pinctrl = Lookup(*dictionary, "pinctrl-compatible");
  ASSERT_NE(pinctrl, nullptr);
  EXPECT_EQ(pinctrl->str().value(),
            std::string(GetParam().pinctrl)
                .replace(std::string_view(GetParam().pinctrl).find("-pinctrl"),
                         std::string_view("-pinctrl").size(), "-aon-pinctrl"));
  const fmetadata::DictionaryValue* widths = Lookup(*dictionary, "gpio-bank-widths");
  ASSERT_NE(widths, nullptr);
  EXPECT_EQ(widths->int64_vec().value(), GetParam().aon_bank_widths);

  std::optional pins =
      GetMetadata<fpinimpl::Metadata>(*gpio, fpinimpl::Metadata::kSerializableName);
  ASSERT_TRUE(pins.has_value());
  EXPECT_EQ(pins->controller_id(), gpio->instance_id());
  // Pins are numbered as 32 * bank + bit.
  const fpinimpl::Pin* rp1_run = FindPin(*pins, "RP1_RUN");
  ASSERT_NE(rp1_run, nullptr);
  EXPECT_EQ(rp1_run->pin(), 2u);
  const fpinimpl::Pin* hdmi0_scl = FindPin(*pins, "HDMI0_SCL");
  ASSERT_NE(hdmi0_scl, nullptr);
  EXPECT_EQ(hdmi0_scl->pin(), 32u);

  // The `rp1_run_hog` drives RP1_RUN high, which takes RP1 out of reset.
  ASSERT_TRUE(pins->init_steps().has_value());
  const auto& steps = *pins->init_steps();
  bool found = std::ranges::any_of(steps, [](const fpinimpl::InitStep& step) {
    return step.call().has_value() && step.call()->pin() == 2 &&
           step.call()->call().buffer_mode().has_value() &&
           step.call()->call().buffer_mode().value() ==
               fuchsia_hardware_gpio::BufferMode::kOutputHigh;
  });
  EXPECT_TRUE(found);
}

TEST_P(Rpi5VisitorsTest, Resets) {
  const fpbus::Node* rescal = PbusNode("reset-controller-119500");
  ASSERT_NE(rescal, nullptr);
  EXPECT_EQ(MmioBases(*rescal), (std::vector<uint64_t>{0x10'0011'9500}));
  std::optional rescal_metadata =
      GetMetadata<freset::Metadata>(*rescal, freset::Metadata::kSerializableName);
  ASSERT_TRUE(rescal_metadata.has_value());
  ASSERT_TRUE(rescal_metadata->resets().has_value());
  EXPECT_EQ(rescal_metadata->resets()->size(), 1u);

  const fpbus::Node* reset = PbusNode("reset-controller-1504318");
  ASSERT_NE(reset, nullptr);
  EXPECT_EQ(MmioBases(*reset), (std::vector<uint64_t>{0x10'0150'4318}));
  std::optional reset_metadata =
      GetMetadata<freset::Metadata>(*reset, freset::Metadata::kSerializableName);
  ASSERT_TRUE(reset_metadata.has_value());
  ASSERT_TRUE(reset_metadata->resets().has_value());
  // The PCIe2 bridge reset.
  EXPECT_TRUE(std::ranges::any_of(*reset_metadata->resets(), [](const auto& descriptor) {
    return descriptor.reset_id() == 0x2cu;
  }));
}

TEST_P(Rpi5VisitorsTest, Pcie2) {
  const fpbus::Node* pcie = PbusNode("pcie-1000120000");
  ASSERT_NE(pcie, nullptr);
  EXPECT_EQ(MmioBases(*pcie), (std::vector<uint64_t>{0x10'0012'0000}));
  ASSERT_TRUE(pcie->bti().has_value());
  EXPECT_EQ(pcie->bti()->size(), 1u);
  // GIC SPIs 233 and 234, level-high, named after `interrupt-names`.
  ASSERT_TRUE(pcie->irq().has_value());
  ASSERT_EQ(pcie->irq()->size(), 2u);
  for (auto [index, intid, name] :
       {std::tuple(0u, 32u + 233, "pcie"), std::tuple(1u, 32u + 234, "msi")}) {
    const fpbus::Irq& irq = (*pcie->irq())[index];
    EXPECT_EQ(irq.irq()->irq().value(), intid) << name;
    EXPECT_EQ(irq.mode(), fpbus::ZirconInterruptMode::kLevelHigh) << name;
    EXPECT_EQ(irq.name(), name);
  }

  // Its `msi-parent`, mip0: only its registers. The driver creates the interrupts of its MSIs
  // itself, from the metadata.
  constexpr uint32_t kMipMsiCount = 64;
  const fpbus::Node* mip = PbusNode("msi-controller-1000130000");
  ASSERT_NE(mip, nullptr);
  EXPECT_EQ(MmioBases(*mip), (std::vector<uint64_t>{0x10'0013'0000}));
  EXPECT_TRUE(mip->irq().value_or(std::vector<fpbus::Irq>{}).empty());

  std::optional dictionary = GetMetadata<fmetadata::Dictionary>(*pcie, kDictionaryMetadataId);
  ASSERT_TRUE(dictionary.has_value());
  const fmetadata::DictionaryValue* ranges = Lookup(*dictionary, "ranges");
  ASSERT_NE(ranges, nullptr);
  EXPECT_EQ(ranges->int64_vec().value(), (std::vector<int64_t>{
                                             kPciMem32,
                                             0x0,
                                             0x1f'0000'0000,
                                             0xffff'fffc,
                                             kPciMem64Prefetchable,
                                             0x4'0000'0000,
                                             0x1c'0000'0000,
                                             0x3'0000'0000,
                                         }));
  const fmetadata::DictionaryValue* dma_ranges = Lookup(*dictionary, "dma-ranges");
  ASSERT_NE(dma_ranges, nullptr);
  EXPECT_EQ(dma_ranges->int64_vec().value(), (std::vector<int64_t>{
                                                 kPciMem32,
                                                 0x0,
                                                 0x1f'0000'0000,
                                                 0x40'0000,
                                                 kPciMem64Prefetchable,
                                                 0x10'0000'0000,
                                                 0x0,
                                                 0x10'0000'0000,
                                                 kPciMem64,
                                                 0xff'ffff'f000,
                                                 0x10'0013'0000,
                                                 0x1000,
                                             }));
  const fmetadata::DictionaryValue* max_link_speed = Lookup(*dictionary, "max-link-speed");
  ASSERT_NE(max_link_speed, nullptr);
  EXPECT_EQ(max_link_speed->int64().value(), 2);
  // The second `reg` entry of mip0, its `brcm,msi-offset`, its number of MSIs, and the interrupt
  // of its first MSI, GIC SPI 128 (its `msi-ranges`).
  for (auto [key, value] :
       {std::pair("msi-address", int64_t{0xff'ffff'f000}), std::pair("msi-offset", int64_t{0}),
        std::pair("msi-count", int64_t{kMipMsiCount}),
        std::pair("msi-interrupt", int64_t{32 + 128})}) {
    const fmetadata::DictionaryValue* entry = Lookup(*dictionary, key);
    ASSERT_NE(entry, nullptr) << key;
    EXPECT_EQ(entry->int64().value(), value) << key;
  }

  // The platform device, the resets in the order of `reset-names`, then the platform device of
  // mip0.
  const fuchsia_driver_framework::CompositeNodeSpec* spec = CompositeSpec("pcie-1000120000");
  ASSERT_NE(spec, nullptr);
  ASSERT_TRUE(spec->parents2().has_value());
  ASSERT_EQ(spec->parents2()->size(), 4u);
  for (auto [index, name] :
       {std::pair(1u, "rescal"), std::pair(2u, "bridge"), std::pair(3u, "mip")}) {
    EXPECT_TRUE(fdf_devicetree::testing::CheckHasProperties(
        {fdf::MakeProperty2(bind_fuchsia::NAME, name)}, (*spec->parents2())[index].properties(),
        /*allow_additional_properties=*/true))
        << name;
  }
  const std::vector<fuchsia_driver_framework::BindRule2>& mip_rules =
      (*spec->parents2())[3].bind_rules();
  auto instance =
      std::ranges::find_if(mip_rules, [](const fuchsia_driver_framework::BindRule2& rule) {
        return rule.key() == bind_fuchsia::PLATFORM_DEV_INSTANCE_ID;
      });
  ASSERT_NE(instance, mip_rules.end());
  ASSERT_EQ(instance->values().size(), 1u);
  ASSERT_TRUE(mip->instance_id().has_value());
  EXPECT_EQ(instance->values()[0].int_value().value(), *mip->instance_id());
}

// RP1 is a platform device with no resources (its registers are RP1's PCI BAR), in a composite
// with RP1's PCI function, for the rp1 driver.
TEST_P(Rpi5VisitorsTest, Rp1) {
  const fpbus::Node* rp1 = PbusNode("rp1");
  ASSERT_NE(rp1, nullptr);
  EXPECT_TRUE(MmioBases(*rp1).empty());
  EXPECT_TRUE(rp1->irq().value_or(std::vector<fpbus::Irq>{}).empty());

  const fuchsia_driver_framework::CompositeNodeSpec* spec = CompositeSpec("rp1");
  ASSERT_NE(spec, nullptr);
  ASSERT_TRUE(spec->parents2().has_value());
  ASSERT_EQ(spec->parents2()->size(), 2u);
  EXPECT_TRUE(fdf_devicetree::testing::CheckHasBindRules(
      {
          fdf::MakeAcceptBindRule(bind_fuchsia::SERVICE, "fuchsia.hardware.pci.Service"),
          fdf::MakeAcceptBindRule(bind_fuchsia::PCI_VID, 0x1de4u),
          fdf::MakeAcceptBindRule(bind_fuchsia::PCI_DID, 0x0001u),
      },
      (*spec->parents2())[1].bind_rules(), /*allow_additional_rules=*/false));
  EXPECT_TRUE(fdf_devicetree::testing::CheckHasProperties(
      {
          fdf::MakeProperty2(bind_fuchsia::SERVICE, "fuchsia.hardware.pci.Service"),
          fdf::MakeProperty2(bind_fuchsia::PCI_VID, 0x1de4u),
          fdf::MakeProperty2(bind_fuchsia::PCI_DID, 0x0001u),
      },
      (*spec->parents2())[1].properties(), /*allow_additional_properties=*/false));
}

// The metadata of the RP1 clock controller (clocks@18000), for the rp1-clk driver.
TEST_P(Rpi5VisitorsTest, Rp1Clocks) {
  const fpbus::Node* rp1 = PbusNode("rp1");
  ASSERT_NE(rp1, nullptr);

  // The clocks that the enabled RP1 peripherals use: adc, ethernet and dma.
  std::optional clock_ids = GetMetadata<fclockimpl::ClockIdsMetadata>(
      *rp1, std::string("18000/") + fclockimpl::ClockIdsMetadata::kSerializableName);
  ASSERT_TRUE(clock_ids.has_value());
  ASSERT_TRUE(clock_ids->clock_nodes().has_value());
  std::vector<std::tuple<uint32_t, uint32_t, std::string>> clock_nodes;
  for (const fclockimpl::ClockNodeDescriptor& node : *clock_ids->clock_nodes()) {
    clock_nodes.emplace_back(node.node_id().value_or(~0u), node.clock_id().value_or(~0u),
                             node.name().value_or(""));
  }
  // RP1_CLK_ADC, RP1_CLK_SYS, RP1_CLK_ETH_TSU, RP1_CLK_ETH and RP1_CLK_DMA.
  EXPECT_EQ(clock_nodes, (std::vector<std::tuple<uint32_t, uint32_t, std::string>>{
                             {0, 30, "adcclk"},
                             {1, 12, "pclk"},
                             {2, 12, "hclk"},
                             {3, 29, "tsu_clk"},
                             {4, 16, "tx_clk"},
                             {5, 14, "core-clk"},
                             {6, 12, "cfgr-clk"},
                         }));

  // The `assigned-clock-rates` of the controller, in order, without disabling the clocks first.
  std::optional init = GetMetadata<fclockimpl::InitMetadata>(
      *rp1, std::string("18000/") + fclockimpl::InitMetadata::kSerializableName);
  ASSERT_TRUE(init.has_value());
  std::vector<std::pair<uint32_t, uint64_t>> rates;
  for (const fclockimpl::InitStep& step : init->steps()) {
    ASSERT_TRUE(step.id().has_value());
    ASSERT_TRUE(step.call().has_value());
    ASSERT_EQ(step.call()->Which(), fclockimpl::InitCall::Tag::kRateHz);
    rates.emplace_back(*step.id(), step.call()->rate_hz().value());
  }
  EXPECT_EQ(rates, (std::vector<std::pair<uint32_t, uint64_t>>{
                       {0, 1'000'000'000},  // RP1_PLL_SYS_CORE
                       {1, 1'536'000'000},  // RP1_PLL_AUDIO_CORE
                       {3, 200'000'000},    // RP1_PLL_SYS
                       {9, 125'000'000},    // RP1_PLL_SYS_SEC
                       {16, 125'000'000},   // RP1_CLK_ETH
                       {4, 61'440'000},     // RP1_PLL_AUDIO
                       {10, 153'600'000},   // RP1_PLL_AUDIO_SEC
                       {12, 200'000'000},   // RP1_CLK_SYS
                       {6, 100'000'000},    // RP1_PLL_SYS_PRI_PH
                       {13, 50'000'000},    // RP1_CLK_SLOW_SYS
                       {31, 1'000'000},     // RP1_CLK_SDIO_TIMER
                       {32, 200'000'000},   // RP1_CLK_SDIO_ALT_SRC
                       {29, 50'000'000},    // RP1_CLK_ETH_TSU
                   }));
}

// The clock references of the RP1 Ethernet controller (ethernet@100000), for the rp1 driver: its
// entries of the clock controller's ClockIdsMetadata.
TEST_P(Rpi5VisitorsTest, Rp1ClockReferences) {
  const fpbus::Node* rp1 = PbusNode("rp1");
  ASSERT_NE(rp1, nullptr);

  std::optional parents = GetMetadata<fclockimpl::ClockIdsMetadata>(
      *rp1, std::string("100000/") + Rp1Visitor::kClockReferencesMetadataId);
  ASSERT_TRUE(parents.has_value());
  ASSERT_TRUE(parents->clock_nodes().has_value());
  std::vector<std::tuple<uint32_t, uint32_t, std::string>> clock_nodes;
  for (const fclockimpl::ClockNodeDescriptor& node : *parents->clock_nodes()) {
    clock_nodes.emplace_back(node.node_id().value_or(~0u), node.clock_id().value_or(~0u),
                             node.name().value_or(""));
  }
  EXPECT_EQ(clock_nodes, (std::vector<std::tuple<uint32_t, uint32_t, std::string>>{
                             {1, 12, "pclk"},
                             {2, 12, "hclk"},
                             {3, 29, "tsu_clk"},
                             {4, 16, "tx_clk"},
                         }));

  // The clock controller references no clocks.
  EXPECT_FALSE(GetMetadata<fclockimpl::ClockIdsMetadata>(
                   *rp1, std::string("18000/") + Rp1Visitor::kClockReferencesMetadataId)
                   .has_value());
}

// The RP1 Ethernet controller's MAC address: the devicetrees have the placeholder that the
// firmware fills in (`local-mac-address = [00 00 00 00 00 00]`), which isn't valid, so there's no
// metadata and rp1-gem falls back to the controller's address.
TEST_P(Rpi5VisitorsTest, Rp1MacAddress) {
  const fpbus::Node* rp1 = PbusNode("rp1");
  ASSERT_NE(rp1, nullptr);
  EXPECT_FALSE(GetMetadata<fuchsia_boot_metadata::MacAddressMetadata>(
                   *rp1, std::string("100000/") +
                             fuchsia_boot_metadata::MacAddressMetadata::kSerializableName)
                   .has_value());
}

// How RP1's bus masters see the system bus: rp1's dma-ranges composed with the PCIe controller's.
TEST_P(Rpi5VisitorsTest, Rp1DmaRanges) {
  const fpbus::Node* rp1 = PbusNode("rp1");
  ASSERT_NE(rp1, nullptr);
  for (const char* peripheral : {"100000/", "18000/"}) {
    std::optional dictionary =
        GetMetadata<fmetadata::Dictionary>(*rp1, std::string(peripheral) + kDictionaryMetadataId);
    ASSERT_TRUE(dictionary.has_value()) << peripheral;
    const fmetadata::DictionaryValue* dma_ranges = Lookup(*dictionary, "dma-ranges");
    ASSERT_NE(dma_ranges, nullptr);
    ASSERT_TRUE(dma_ranges->int64_vec().has_value());
    EXPECT_EQ(dma_ranges->int64_vec().value(), (std::vector<int64_t>{
                                                   // RAM, through the 64-bit inbound window.
                                                   0x10'0000'0000,
                                                   0x0,
                                                   0x10'0000'0000,
                                                   // RP1's own peripherals, through BAR 1.
                                                   0xc0'4000'0000,
                                                   0x1f'0000'0000,
                                                   0x40'0000,
                                               }));
  }
}

TEST_P(Rpi5VisitorsTest, SkippedNodes) {
  // Disabled in the base devicetree.
  EXPECT_FALSE(IsPublished("pcie-1000100000"));
  EXPECT_FALSE(IsPublished("pcie-1000110000"));
  // Behind PCIe2: RP1's peripherals are reached through the rp1 driver.
  EXPECT_FALSE(IsPublished("clocks-18000"));
  EXPECT_FALSE(IsPublished("serial-30000"));
  for (const fpbus::Node& node : publisher().GetPbusNodes()) {
    for (uint64_t base : MmioBases(node)) {
      // The peripherals of RP1 are behind the PCIe2 outbound windows.
      EXPECT_FALSE(base >= 0x1c'0000'0000 && base < 0x20'0000'0000) << *node.name();
    }
  }
  EXPECT_FALSE(IsPublished("__symbols__"));
  EXPECT_FALSE(IsPublished("__overrides__"));
}

// The platform bus rejects a node whose resources aren't complete (platform-bus.cc), and the
// MSI controllers have a reg entry that isn't a CPU address.
TEST_P(Rpi5VisitorsTest, ValidResources) {
  for (const fpbus::Node& node : publisher().GetPbusNodes()) {
    // The bounds of `fuchsia.hardware.platform.bus/Node`: the platform bus can't receive a node
    // with more.
    EXPECT_LE(node.mmio().value_or(std::vector<fpbus::Mmio>{}).size(), fpbus::kMaxMmio)
        << *node.name();
    EXPECT_LE(node.irq().value_or(std::vector<fpbus::Irq>{}).size(), fpbus::kMaxIrq)
        << *node.name();
    EXPECT_LE(node.bti().value_or(std::vector<fpbus::Bti>{}).size(), fpbus::kMaxBti)
        << *node.name();
    for (const fpbus::Mmio& mmio : node.mmio().value_or(std::vector<fpbus::Mmio>{})) {
      EXPECT_TRUE(mmio.base().has_value() && mmio.length().has_value()) << *node.name();
    }
    for (const fpbus::Irq& irq : node.irq().value_or(std::vector<fpbus::Irq>{})) {
      EXPECT_TRUE(irq.irq().has_value() && irq.mode().has_value()) << *node.name();
    }
  }
  // Only the registers of the MSI controller, not its doorbell.
  const fpbus::Node* mip = PbusNode("msi-controller-1000130000");
  ASSERT_NE(mip, nullptr);
  EXPECT_EQ(MmioBases(*mip), (std::vector<uint64_t>{0x10'0013'0000}));
}

// The driver framework rejects a second child or composite node spec with the same name.
TEST_P(Rpi5VisitorsTest, UniqueNames) {
  std::set<std::string> children;
  for (const fdf_devicetree::BoardChildNode& child : publisher().GetBoardChildNodes()) {
    EXPECT_TRUE(children.insert(child.name).second) << child.name;
  }
  std::set<std::string> specs;
  for (const auto& spec : publisher().GetCompositeNodeSpecs()) {
    EXPECT_TRUE(specs.insert(spec.name().value_or("")).second) << spec.name().value_or("");
  }
  std::set<std::string> pbus_nodes;
  for (const fpbus::Node& node : publisher().GetPbusNodes()) {
    EXPECT_TRUE(pbus_nodes.insert(node.name().value_or("")).second) << node.name().value_or("");
  }
}

INSTANTIATE_TEST_SUITE_P(Rpi5VisitorsTest, Rpi5VisitorsTest,
                         ::testing::Values(Board{.dtb = "bcm2712-rpi-5-b",
                                                 .pinctrl = "brcm,bcm2712c0-pinctrl",
                                                 .aon_bank_widths = {17, 6}},
                                           Board{.dtb = "bcm2712d0-rpi-5-b",
                                                 .pinctrl = "brcm,bcm2712d0-pinctrl",
                                                 .aon_bank_widths = {15, 6}},
                                           Board{.dtb = "bcm2712-rpi-500",
                                                 .pinctrl = "brcm,bcm2712d0-pinctrl",
                                                 .aon_bank_widths = {15, 6}},
                                           Board{.dtb = "bcm2712-rpi-cm5-cm5io",
                                                 .pinctrl = "brcm,bcm2712c0-pinctrl",
                                                 .aon_bank_widths = {17, 6}}),
                         [](const ::testing::TestParamInfo<Board>& info) {
                           std::string name = info.param.dtb;
                           std::ranges::replace(name, '-', '_');
                           return name;
                         });

}  // namespace
}  // namespace rpi5_dt

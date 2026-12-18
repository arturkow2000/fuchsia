// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "src/devices/board/drivers/rpi5/visitors/brcmstb-gpio-visitor.h"

#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <lib/driver/logging/cpp/logger.h>

#include <algorithm>
#include <utility>

#include "src/devices/board/drivers/rpi5/visitors/linux-devicetree.h"

namespace rpi5_dt {

namespace {

namespace fpbus = fuchsia_hardware_platform_bus;
namespace fpinimpl = fuchsia_hardware_pinimpl;

constexpr char kGpioCompatible[] = "brcm,brcmstb-gpio";
// Only the main GPIO controller has this one.
constexpr char kMainGpioCompatible[] = "brcm,bcm7445-gpio";
// The pin controllers are brcm,bcm2712<stepping>[-aon]-pinctrl.
constexpr std::string_view kPinctrlPrefix = "brcm,bcm2712";
constexpr std::string_view kPinctrlSuffix = "-pinctrl";
constexpr std::string_view kAlwaysOnPinctrl = "-aon-";

constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";
constexpr uint32_t kPinsPerBank = 32;
// The flag of a GPIO specifier for an active-low line (GPIO_ACTIVE_LOW).
constexpr uint32_t kGpioActiveLow = 1;

template <typename FidlType>
zx::result<fpbus::Metadata> Persist(const FidlType& value, std::string id) {
  fit::result persisted = fidl::Persist(value);
  if (persisted.is_error()) {
    fdf::error("Failed to persist {} metadata: {}", id,
               persisted.error_value().FormatDescription());
    return zx::error(persisted.error_value().status());
  }
  return zx::ok(fpbus::Metadata{{.id = std::move(id), .data = std::move(persisted.value())}});
}

// Returns the pins named in `gpio-line-names`, which is indexed like the pins: 32 * bank + bit.
// Names of bits past the width of their bank, empty names and "-" are skipped.
std::vector<fpinimpl::Pin> NamedPins(const std::vector<std::string>& names,
                                     const std::vector<uint32_t>& bank_widths) {
  std::vector<fpinimpl::Pin> pins;
  for (uint32_t index = 0; index < names.size(); index++) {
    const std::string& name = names[index];
    const uint32_t bank = index / kPinsPerBank;
    if (name.empty() || name == "-" || bank >= bank_widths.size() ||
        index % kPinsPerBank >= bank_widths[bank]) {
      continue;
    }
    fpinimpl::Pin pin;
    pin.pin() = index;
    pin.name() = name;
    pins.push_back(std::move(pin));
  }
  return pins;
}

}  // namespace

zx::result<> BrcmstbGpioVisitor::Visit(fdf_devicetree::Node& node,
                                       const devicetree::PropertyDecoder& decoder) {
  zx::result compatibles = node.GetProperty<std::vector<std::string>>("compatible");
  if (compatibles.is_ok()) {
    for (const std::string& compatible : *compatibles) {
      if (compatible.starts_with(kPinctrlPrefix) && compatible.ends_with(kPinctrlSuffix)) {
        return VisitPinController(node, decoder, compatible);
      }
    }
  }
  if (node.GetProperty<bool>("gpio-hog")) {
    fdf_devicetree::Node* parent = node.parent().GetNode();
    if (parent != nullptr && IsCompatible(*parent, kGpioCompatible)) {
      return VisitHog(node);
    }
  }
  return zx::ok();
}

zx::result<> BrcmstbGpioVisitor::VisitPinController(fdf_devicetree::Node& node,
                                                    const devicetree::PropertyDecoder& decoder,
                                                    std::string compatible) {
  std::optional reg_property = decoder.FindProperty("reg");
  std::optional reg = reg_property ? reg_property->AsReg(decoder) : std::nullopt;
  if (!reg || reg->size() == 0 || !(*reg)[0].address() || !(*reg)[0].size()) {
    fdf::warn("Pin controller '{}' has no registers", node.name());
    return zx::ok();
  }
  std::optional base = decoder.TranslateAddress(*(*reg)[0].address());
  if (!base) {
    fdf::warn("Failed to translate the registers of pin controller '{}'", node.name());
    return zx::ok();
  }
  fpbus::Mmio mmio;
  mmio.name() = "pinctrl";
  mmio.base() = *base;
  mmio.length() = *(*reg)[0].size();
  const bool always_on = compatible.find(kAlwaysOnPinctrl) != std::string::npos;
  pin_controllers_.push_back(
      {.compatible = std::move(compatible), .always_on = always_on, .mmio = std::move(mmio)});
  return zx::ok();
}

zx::result<> BrcmstbGpioVisitor::VisitHog(fdf_devicetree::Node& node) {
  fdf_devicetree::Node* controller = node.parent().GetNode();
  zx::result gpio_cells = controller->GetProperty<uint32_t>("#gpio-cells");
  zx::result gpios = node.GetProperty<std::vector<uint32_t>>("gpios");
  if (gpio_cells.is_error() || *gpio_cells == 0 || gpios.is_error() ||
      gpios->size() % *gpio_cells != 0) {
    fdf::warn("GPIO hog '{}' has invalid gpios", node.name());
    return zx::ok();
  }

  std::optional<bool> output_high;
  if (node.GetProperty<bool>("output-high")) {
    output_high = true;
  } else if (node.GetProperty<bool>("output-low")) {
    output_high = false;
  } else if (!node.GetProperty<bool>("input")) {
    fdf::warn("GPIO hog '{}' has no direction", node.name());
    return zx::ok();
  }

  std::vector<fpinimpl::InitStep>& steps = hogs_[controller->id()];
  for (size_t i = 0; i < gpios->size(); i += *gpio_cells) {
    const uint32_t pin = (*gpios)[i];
    const bool active_low = *gpio_cells > 1 && ((*gpios)[i + 1] & kGpioActiveLow);
    fuchsia_hardware_gpio::BufferMode mode = fuchsia_hardware_gpio::BufferMode::kInput;
    if (output_high) {
      mode = *output_high != active_low ? fuchsia_hardware_gpio::BufferMode::kOutputHigh
                                        : fuchsia_hardware_gpio::BufferMode::kOutputLow;
    }
    steps.push_back(fpinimpl::InitStep::WithCall({{
        .pin = pin,
        .call = fpinimpl::InitCall::WithBufferMode(mode),
    }}));
  }
  return zx::ok();
}

zx::result<> BrcmstbGpioVisitor::FinalizeNode(fdf_devicetree::Node& node) {
  if (!IsCompatible(node, kGpioCompatible) || !IsEnabled(node)) {
    return zx::ok();
  }

  const bool always_on = !IsCompatible(node, kMainGpioCompatible);
  std::vector<const PinController*> candidates;
  for (const PinController& pin_controller : pin_controllers_) {
    if (pin_controller.always_on == always_on) {
      candidates.push_back(&pin_controller);
    }
  }
  if (candidates.size() != 1) {
    fdf::warn("Found {} {} pin controllers for GPIO controller '{}', expected 1", candidates.size(),
              always_on ? "always-on" : "main", node.name());
    return zx::ok();
  }
  const PinController& pin_controller = *candidates[0];

  zx::result bank_widths = node.GetProperty<std::vector<uint32_t>>("brcm,gpio-bank-widths");
  if (bank_widths.is_error()) {
    fdf::warn("GPIO controller '{}' has no brcm,gpio-bank-widths", node.name());
    return zx::ok();
  }

  namespace fmetadata = fuchsia_driver_metadata;
  fmetadata::Dictionary dictionary;
  std::vector<fmetadata::DictionaryEntry>& entries = dictionary.entries().emplace();
  entries.emplace_back("pinctrl-compatible",
                       fmetadata::DictionaryValue::WithStr(pin_controller.compatible));
  entries.emplace_back("gpio-bank-widths",
                       fmetadata::DictionaryValue::WithInt64Vec(
                           std::vector<int64_t>(bank_widths->begin(), bank_widths->end())));
  zx::result dictionary_metadata = Persist(dictionary, kDictionaryMetadataId);
  if (dictionary_metadata.is_error()) {
    return dictionary_metadata.take_error();
  }

  fpinimpl::Metadata pin_metadata;
  pin_metadata.controller_id() = node.id();
  zx::result names = node.GetProperty<std::vector<std::string>>("gpio-line-names");
  pin_metadata.pins() =
      names.is_ok() ? NamedPins(*names, *bank_widths) : std::vector<fpinimpl::Pin>{};
  if (auto hogs = hogs_.find(node.id()); hogs != hogs_.end()) {
    pin_metadata.init_steps() = std::move(hogs->second);
  }
  zx::result pin_metadata_persisted = Persist(pin_metadata, fpinimpl::Metadata::kSerializableName);
  if (pin_metadata_persisted.is_error()) {
    return pin_metadata_persisted.take_error();
  }

  node.AddMmio(pin_controller.mmio);
  node.AddMetadata(std::move(dictionary_metadata.value()));
  node.AddMetadata(std::move(pin_metadata_persisted.value()));
  return zx::ok();
}

}  // namespace rpi5_dt

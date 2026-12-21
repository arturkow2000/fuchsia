// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_BRCMSTB_PCIE_H_
#define SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_BRCMSTB_PCIE_H_

#include <fidl/fuchsia.driver.metadata/cpp/fidl.h>
#include <fidl/fuchsia.hardware.pci.root/cpp/driver/wire.h>
#include <fidl/fuchsia.hardware.pci.root/cpp/wire.h>
#include <fidl/fuchsia.hardware.reset/cpp/wire.h>
#include <lib/async/cpp/wait.h>
#include <lib/driver/component/cpp/driver_base2.h>
#include <lib/driver/mmio/cpp/mmio.h>
#include <lib/pci/root_host.h>
#include <lib/zx/bti.h>
#include <lib/zx/eventpair.h>
#include <lib/zx/resource.h>
#include <lib/zx/result.h>
#include <lib/zx/vmo.h>
#include <zircon/types.h>

#include <map>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "src/devices/pci/drivers/brcmstb-pcie/mip.h"

namespace brcmstb_pcie {

// The ID of the metadata holding the devicetree properties of the controller.
inline constexpr char kDictionaryMetadataId[] = "fuchsia.driver.metadata.Dictionary";
// The key of the outbound windows in the dictionary metadata (required). The value is the
// devicetree `ranges` of the controller, as groups of four integers: the PCI address space (the
// `phys.hi` cell), the PCI address, the CPU address and the size.
inline constexpr char kRangesKey[] = "ranges";
// The key of the inbound windows in the dictionary metadata (required): the devicetree
// `dma-ranges`, in the same format as `kRangesKey`.
inline constexpr char kDmaRangesKey[] = "dma-ranges";
// The key of the highest link speed (generation) in the dictionary metadata (optional): the
// devicetree `max-link-speed`.
inline constexpr char kMaxLinkSpeedKey[] = "max-link-speed";
// The keys of the MSI controller, a MIP, in the dictionary metadata (optional, all or none): the
// PCI address that the devices write their MSIs to, the data of the first MSI, the number of MSIs,
// and the GIC interrupt of the first MSI (MSI n raises interrupt `msi-interrupt` + n).
inline constexpr char kMsiAddressKey[] = "msi-address";
inline constexpr char kMsiOffsetKey[] = "msi-offset";
inline constexpr char kMsiCountKey[] = "msi-count";
inline constexpr char kMsiInterruptKey[] = "msi-interrupt";

// The composite parent of the MIP, a platform device with its registers (MMIO 0). It has no
// interrupts: the driver creates those of the MSIs from the IRQ resource, as a platform device
// can't have 64 interrupts (it gets a node property for each).
inline constexpr char kMipParentName[] = "mip";

// The space code of a window (bits 24-25 of `phys.hi`).
enum class AddressSpace : uint8_t {
  kConfig = 0,
  kIo = 1,
  kMemory32 = 2,
  kMemory64 = 3,
};

// A window between the CPU and PCI address spaces: the CPU addresses [cpu_base, cpu_base + size)
// are the PCI addresses [pci_base, pci_base + size).
struct Range {
  AddressSpace space;
  bool prefetchable;
  uint64_t pci_base;
  zx_paddr_t cpu_base;
  uint64_t size;

  bool operator==(const Range&) const = default;
};

// The MSI controller of the root complex, a MIP (see `Mip`).
struct MsiMetadata {
  // The PCI address that the devices write their MSIs to.
  uint64_t address;
  // The data of the first MSI.
  uint32_t offset;
  // The number of MSIs.
  uint32_t count;
  // The GIC interrupt of the first MSI.
  uint32_t interrupt;

  bool operator==(const MsiMetadata&) const = default;
};

// The devicetree properties of the controller, passed by the board driver.
struct Metadata {
  // The outbound windows, through which the CPU reaches the devices.
  std::vector<Range> ranges;
  // The inbound windows, through which the devices reach the system bus.
  std::vector<Range> dma_ranges;
  // The highest link speed, if limited.
  std::optional<uint32_t> max_link_speed;
  // The MSI controller, if the devices can use MSIs.
  std::optional<MsiMetadata> msi;

  bool operator==(const Metadata&) const = default;
};

// Returns the properties in `dictionary`.
zx::result<Metadata> ParseMetadata(const fuchsia_driver_metadata::Dictionary& dictionary);

// Returns the value of `RcBarConfigLo.size` for an inbound window of `size` bytes, or 0 if the
// size isn't supported (it must be a power of two from 4 KiB to 64 GiB).
uint32_t EncodeInboundWindowSize(uint64_t size);

// Programs the outbound window `window` (from 0) of the controller with registers `mmio`.
zx::result<> SetOutboundWindow(fdf::MmioBuffer& mmio, uint32_t window, const Range& range);

// Programs the inbound window `window` (from 1) of the controller with registers `mmio`.
zx::result<> SetInboundWindow(fdf::MmioBuffer& mmio, uint32_t window, const Range& range);

// The bus behind the root port: the link to the only supported device, RP1.
inline constexpr uint8_t kDownstreamBus = 1;
// The IDs of RP1, the southbridge of the Raspberry Pi 5.
inline constexpr uint32_t kRp1VendorId = 0x1de4;
inline constexpr uint32_t kRp1DeviceId = 0x0001;

// Returns the window of the root port, which the BARs of the device are allocated from: the
// non-prefetchable 32-bit outbound window of `ranges`, shrunk to the granularity of the windows of
// the root port. It must translate the addresses by a multiple of 4 GiB (see `GetAddressSpace`).
zx::result<Range> FindBarWindow(const std::vector<Range>& ranges);

// Returns the CPU address of the `size` bytes at `pci_address` in `window`.
zx::result<zx_paddr_t> PciToCpu(const Range& window, uint64_t pci_address, uint64_t size);

// Programs the type 1 header of the root port of the controller with registers `mmio` as firmware
// would: the bus numbers of the link, the non-prefetchable window `bar_window`, and no I/O or
// prefetchable window.
void ConfigureRootPort(fdf::MmioBuffer& mmio, const Range& bar_window);

// Points the entry `index` of the MSI-X table at `table_offset` in `table` at `address` with
// `data`, and unmasks it, as the kernel does for the MSIs it allocates. `table` is mapped with
// `cache_policy`, which the PCI bus driver has set already.
zx::result<> SetMsixEntry(zx::vmo table, uint64_t table_offset, uint32_t index, uint64_t address,
                          uint32_t data, uint32_t cache_policy = ZX_CACHE_POLICY_UNCACHED_DEVICE);

// Driver for the root complex of the Broadcom STB PCIe controller (brcm,bcm2712-pcie).
//
// It serves `fuchsia.hardware.pci.root` for the PCI bus driver. The configuration space isn't
// memory mapped as ECAM: the driver serves the accesses through `Config`.
//
// The board driver passes:
// - the registers of the controller (MMIO 0),
// - the BTI of the devices behind it (BTI 0),
// - the windows and the link speed (the dictionary metadata, see `Metadata`),
// - the resistor calibration ("rescal") and the bridge reset ("bridge") as composite parents,
// - optionally, its MSI controller, a MIP: its platform device as a composite parent
//   (`kMipParentName`), and its MSI address, data, number of MSIs and first interrupt (the
//   dictionary metadata).
//
// The bring-up follows Linux's `pcie-brcmstb.c` for the BCM2712. The driver allocates the MSIs
// itself, from the MIP, rather than from the kernel: the GIC of the BCM2712 has no MSI frame.
// Legacy interrupts are not supported yet.
//
// Only RP1 behind PCIe2 of the Raspberry Pi 5 is supported: the driver fails to start if another
// device is on the link. The PCI bus driver relies on firmware to set up the bridges and doesn't
// translate between CPU and PCI addresses, so the driver sets up the root port for that one device
// and relies on the translation of the window being a multiple of 4 GiB. See README.md.
class BrcmstbPcie : public fdf::DriverBase2,
                    public fidl::WireServer<fuchsia_hardware_pci_root::Root>,
                    public fdf::WireServer<fuchsia_hardware_pci_root::Config> {
 public:
  BrcmstbPcie() : fdf::DriverBase2("brcmstb-pcie") {}

  zx::result<> Start(fdf::DriverContext context) override;

  // fuchsia_hardware_pci_root::Root implementations:
  void GetBti(GetBtiRequestView request, GetBtiCompleter::Sync& completer) override;
  void GetPlatformInfo(GetPlatformInfoCompleter::Sync& completer) override;
  void GetCam(GetCamCompleter::Sync& completer) override;
  void GetLegacyInterrupt(GetLegacyInterruptRequestView request,
                          GetLegacyInterruptCompleter::Sync& completer) override;
  void GetAddressSpace(GetAddressSpaceRequestView request,
                       GetAddressSpaceCompleter::Sync& completer) override;
  void AllocateMsi(AllocateMsiRequestView request, AllocateMsiCompleter::Sync& completer) override;
  void GetMsiHandle(GetMsiHandleRequestView request,
                    GetMsiHandleCompleter::Sync& completer) override;

  // fuchsia_hardware_pci_root::Config implementations:
  void Read8(Read8RequestView request, fdf::Arena& arena, Read8Completer::Sync& completer) override;
  void Read16(Read16RequestView request, fdf::Arena& arena,
              Read16Completer::Sync& completer) override;
  void Read32(Read32RequestView request, fdf::Arena& arena,
              Read32Completer::Sync& completer) override;
  void Write8(Write8RequestView request, fdf::Arena& arena,
              Write8Completer::Sync& completer) override;
  void Write16(Write16RequestView request, fdf::Arena& arena,
               Write16Completer::Sync& completer) override;
  void Write32(Write32RequestView request, fdf::Arena& arena,
               Write32Completer::Sync& completer) override;

 private:
  // Resets the controller, programs the windows and brings up the link.
  zx::result<> InitHardware();
  // Asserts (`asserted`) or deasserts the bridge reset.
  zx::result<> SetBridgeReset(bool asserted);
  // Sets up the controller (`brcm_pcie_setup`).
  zx::result<> Setup();
  // Sets up the BCM2712 specifics (`brcm_pcie_post_setup_bcm2712`).
  zx::result<> PostSetup();
  // Brings up the link (`brcm_pcie_start_link`).
  zx::result<> StartLink();
  // Checks that the device on the link is RP1, with 32-bit BARs only.
  zx::result<> CheckDownstreamDevice();
  // Sets up the MIP from its platform device and the IRQ resource in `incoming`, and
  // `metadata_.msi`.
  zx::result<> InitMip(fdf::Namespace& incoming);
  // Writes `data` to the PHY register `reg` of `port`.
  zx::result<> MdioWrite(uint8_t port, uint8_t reg, uint16_t data);

  // Returns the offset in the registers of `width` bytes at `offset` of the configuration space of
  // `address`, or `std::nullopt` if the function can't be reached (configuration reads then return
  // all ones). It selects the function in `ExtCfgIndex` if needed.
  zx::result<std::optional<uint32_t>> MapConfig(const fuchsia_hardware_pci::wire::Bdf& address,
                                                uint16_t offset, size_t width);
  // Returns the value of a configuration read of `width` bytes at `offset` of `address`.
  zx::result<uint32_t> ReadConfig(const fuchsia_hardware_pci::wire::Bdf& address, uint16_t offset,
                                  size_t width);
  // Writes `value` to `width` bytes at `offset` of the configuration space of `address`.
  zx::result<> WriteConfig(const fuchsia_hardware_pci::wire::Bdf& address, uint16_t offset,
                           size_t width, uint32_t value);

  zx::result<> Serve(std::vector<fuchsia_driver_framework::Offer>& offers);

  std::string name_;
  std::optional<fdf::MmioBuffer> mmio_;
  zx::bti bti_;
  zx::resource mmio_resource_;
  Metadata metadata_;
  // The window of the root port (see `FindBarWindow`).
  Range bar_window_{};
  fidl::WireSyncClient<fuchsia_hardware_reset::Reset> rescal_;
  fidl::WireSyncClient<fuchsia_hardware_reset::Reset> bridge_;
  // Hands out `bar_window_`, at its CPU addresses.
  std::optional<PciRootHost> root_host_;

  // The MSIs that the PCI bus driver allocated for a device.
  struct MsiAllocation {
    // The first MSI, and the number of MSIs.
    uint32_t first;
    uint32_t count;
    // The peer of the handle that the PCI bus driver holds for the allocation, and the wait for its
    // closing, which releases the MSIs.
    zx::eventpair peer;
    std::unique_ptr<async::WaitOnce> wait;
  };

  // The MSI controller, if the devices can use MSIs.
  std::optional<Mip> mip_;
  // The allocations, by the koid of the handle that the PCI bus driver holds.
  std::map<zx_koid_t, MsiAllocation> msi_allocations_;

  fidl::ServerBindingGroup<fuchsia_hardware_pci_root::Root> root_bindings_;
  fdf::ServerBindingGroup<fuchsia_hardware_pci_root::Config> config_bindings_;
  fidl::ClientEnd<fuchsia_driver_framework::NodeController> node_controller_;
};

}  // namespace brcmstb_pcie

#endif  // SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_BRCMSTB_PCIE_H_

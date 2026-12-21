// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_REGISTERS_H_
#define SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_REGISTERS_H_

#include <stdint.h>

#include <hwreg/bitfields.h>

// Registers of the Broadcom STB PCIe controller, as laid out on the BCM7712/BCM2712. The names and
// the layout follow Linux's `drivers/pci/controller/pcie-brcmstb.c`.
namespace brcmstb_pcie {

// The configuration space of the root port is at the start of the registers.
inline constexpr uint32_t kRootPortConfigOffset = 0x0;
// The size of a function's configuration space.
inline constexpr uint32_t kConfigSize = 0x1000;
// The configuration space of the function selected by `ExtCfgIndex`.
inline constexpr uint32_t kExtCfgDataOffset = 0x8000;
// The offset of the PCI Express capability in the configuration space of the root port
// (`BRCM_PCIE_CAP_REGS`).
inline constexpr uint32_t kPcieCapOffset = 0xac;

// The number of outbound windows (`BRCM_NUM_PCIE_OUT_WINS`).
inline constexpr uint32_t kOutboundWindowCount = 4;
// The number of inbound windows of the BCM2712, numbered from 1 (`num_inbound_wins`).
inline constexpr uint32_t kInboundWindowCount = 10;

// The registers of the PCI Express capability of the root port (PCIe r5.0, 7.5.3).

class PcieRootControl : public hwreg::RegisterBase<PcieRootControl, uint16_t> {
 public:
  DEF_BIT(4, crs_software_visibility_enable);
  static auto Get() { return hwreg::RegisterAddr<PcieRootControl>(kPcieCapOffset + 0x1c); }
};

class PcieRootCapabilities : public hwreg::RegisterBase<PcieRootCapabilities, uint16_t> {
 public:
  DEF_BIT(0, crs_software_visibility);
  static auto Get() { return hwreg::RegisterAddr<PcieRootCapabilities>(kPcieCapOffset + 0x1e); }
};

class PcieLinkStatus : public hwreg::RegisterBase<PcieLinkStatus, uint16_t> {
 public:
  DEF_FIELD(9, 4, negotiated_link_width);
  DEF_FIELD(3, 0, current_link_speed);
  static auto Get() { return hwreg::RegisterAddr<PcieLinkStatus>(kPcieCapOffset + 0x12); }
};

class PcieLinkControl2 : public hwreg::RegisterBase<PcieLinkControl2, uint16_t> {
 public:
  DEF_FIELD(3, 0, target_link_speed);
  static auto Get() { return hwreg::RegisterAddr<PcieLinkControl2>(kPcieCapOffset + 0x30); }
};

// The registers of a function's configuration space header, at `config` in the registers
// (`kRootPortConfigOffset` or `kExtCfgDataOffset`) (PCI Local Bus r3.0, 6.1).

class ConfigId : public hwreg::RegisterBase<ConfigId, uint32_t> {
 public:
  DEF_FIELD(31, 16, device_id);
  DEF_FIELD(15, 0, vendor_id);
  static auto Get(uint32_t config) { return hwreg::RegisterAddr<ConfigId>(config + 0x00); }
};

class ConfigBar : public hwreg::RegisterBase<ConfigBar, uint32_t> {
 public:
  static constexpr uint32_t kMemory64 = 0x2;
  // The width of a memory BAR's address.
  DEF_FIELD(2, 1, memory_type);
  DEF_BIT(0, io);
  static auto Get(uint32_t config, uint32_t index) {
    return hwreg::RegisterAddr<ConfigBar>(config + 0x10 + 4 * index);
  }
};
// The number of BARs of a type 0 header.
inline constexpr uint32_t kType0BarCount = 6;

// The registers of the type 1 header of the root port (PCI-to-PCI Bridge Architecture r1.2, 3.2).
// The windows hold PCI addresses, with a granularity of `1 << kBridgeWindowShift` bytes for the
// memory windows.

inline constexpr uint32_t kBridgeWindowShift = 20;

class RootPortBusNumbers : public hwreg::RegisterBase<RootPortBusNumbers, uint32_t> {
 public:
  DEF_FIELD(23, 16, subordinate_bus);
  DEF_FIELD(15, 8, secondary_bus);
  DEF_FIELD(7, 0, primary_bus);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortBusNumbers>(kRootPortConfigOffset + 0x18);
  }
};

class RootPortIoBaseLimit : public hwreg::RegisterBase<RootPortIoBaseLimit, uint16_t> {
 public:
  // Bits 15:12 of the highest and the lowest address of the window.
  DEF_FIELD(15, 12, limit);
  DEF_FIELD(7, 4, base);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortIoBaseLimit>(kRootPortConfigOffset + 0x1c);
  }
};

class RootPortIoBaseLimitUpper : public hwreg::RegisterBase<RootPortIoBaseLimitUpper, uint32_t> {
 public:
  // Bits 31:16 of the highest and the lowest address of the window.
  DEF_FIELD(31, 16, limit);
  DEF_FIELD(15, 0, base);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortIoBaseLimitUpper>(kRootPortConfigOffset + 0x30);
  }
};

class RootPortMemoryBaseLimit : public hwreg::RegisterBase<RootPortMemoryBaseLimit, uint32_t> {
 public:
  // Bits 31:20 of the highest and the lowest address of the window.
  DEF_FIELD(31, 20, limit);
  DEF_FIELD(15, 4, base);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortMemoryBaseLimit>(kRootPortConfigOffset + 0x20);
  }
};

class RootPortPrefetchableBaseLimit
    : public hwreg::RegisterBase<RootPortPrefetchableBaseLimit, uint32_t> {
 public:
  // Bits 31:20 of the highest and the lowest address of the window.
  DEF_FIELD(31, 20, limit);
  DEF_FIELD(15, 4, base);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortPrefetchableBaseLimit>(kRootPortConfigOffset + 0x24);
  }
};

class RootPortPrefetchableBaseUpper
    : public hwreg::RegisterBase<RootPortPrefetchableBaseUpper, uint32_t> {
 public:
  // Bits 63:32 of the lowest address of the window.
  DEF_FIELD(31, 0, base);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortPrefetchableBaseUpper>(kRootPortConfigOffset + 0x28);
  }
};

class RootPortPrefetchableLimitUpper
    : public hwreg::RegisterBase<RootPortPrefetchableLimitUpper, uint32_t> {
 public:
  // Bits 63:32 of the highest address of the window.
  DEF_FIELD(31, 0, limit);
  static auto Get() {
    return hwreg::RegisterAddr<RootPortPrefetchableLimitUpper>(kRootPortConfigOffset + 0x2c);
  }
};

// The private registers of the root port.

class VendorSpecificReg1 : public hwreg::RegisterBase<VendorSpecificReg1, uint32_t> {
 public:
  static constexpr uint32_t kLittleEndian = 0;
  // The byte order of the inbound accesses to the system bus.
  DEF_FIELD(3, 2, endian_mode_bar2);
  static auto Get() { return hwreg::RegisterAddr<VendorSpecificReg1>(0x0188); }
};

class PrivIdVal3 : public hwreg::RegisterBase<PrivIdVal3, uint32_t> {
 public:
  static constexpr uint32_t kPciToPciBridge = 0x060400;
  // The class code the root port reports.
  DEF_FIELD(23, 0, class_code);
  static auto Get() { return hwreg::RegisterAddr<PrivIdVal3>(0x043c); }
};

class PrivLinkCapability : public hwreg::RegisterBase<PrivLinkCapability, uint32_t> {
 public:
  static constexpr uint32_t kAspmL0s = 0x1;
  static constexpr uint32_t kAspmL1 = 0x2;
  // The ASPM states and the link speed the root port advertises.
  DEF_FIELD(11, 10, aspm_support);
  DEF_FIELD(3, 0, max_link_speed);
  static auto Get() { return hwreg::RegisterAddr<PrivLinkCapability>(0x04dc); }
};

// The MDIO interface to the PHY.

class MdioAddr : public hwreg::RegisterBase<MdioAddr, uint32_t> {
 public:
  static constexpr uint32_t kWrite = 0;
  static constexpr uint32_t kRead = 1;
  DEF_BIT(21, port_ext);
  DEF_FIELD(20, 20, command);
  DEF_FIELD(19, 16, port);
  DEF_FIELD(15, 0, register_address);
  static auto Get() { return hwreg::RegisterAddr<MdioAddr>(0x1100); }
};

class MdioWriteData : public hwreg::RegisterBase<MdioWriteData, uint32_t> {
 public:
  // Set by the driver to start the write, cleared by the hardware once it's done.
  DEF_BIT(31, busy);
  DEF_FIELD(30, 0, data);
  static auto Get() { return hwreg::RegisterAddr<MdioWriteData>(0x1104); }
};

// The PHY registers written through MDIO.
inline constexpr uint8_t kMdioPort0 = 0x0;
// Selects the block of PHY registers that the next accesses go to.
inline constexpr uint8_t kMdioSetAddr = 0x1f;

class PlPhyCtl15 : public hwreg::RegisterBase<PlPhyCtl15, uint32_t> {
 public:
  // The period of the power management clock, in ns.
  DEF_FIELD(7, 0, pm_clk_period);
  static auto Get() { return hwreg::RegisterAddr<PlPhyCtl15>(0x184c); }
};

// The registers of the bridge between the system bus and the link.

class MiscCtrl : public hwreg::RegisterBase<MiscCtrl, uint32_t> {
 public:
  static constexpr uint32_t kMaxBurst512 = 0x2;
  DEF_FIELD(21, 20, max_burst_size);
  DEF_BIT(13, cfg_read_ur_mode);
  DEF_BIT(12, scb_access_en);
  DEF_BIT(10, pcie_rcb_mps_mode);
  DEF_BIT(7, pcie_rcb_64b_mode);
  static auto Get() { return hwreg::RegisterAddr<MiscCtrl>(0x4008); }
};

// The PCI address an outbound window starts at.
class CpuToPcieMemWinLo : public hwreg::RegisterBase<CpuToPcieMemWinLo, uint32_t> {
 public:
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<CpuToPcieMemWinLo>(0x400c + window * 8);
  }
};

class CpuToPcieMemWinHi : public hwreg::RegisterBase<CpuToPcieMemWinHi, uint32_t> {
 public:
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<CpuToPcieMemWinHi>(0x4010 + window * 8);
  }
};

// The PCI address of an inbound window ("BAR"), numbered from 1, and its size.
class RcBarConfigLo : public hwreg::RegisterBase<RcBarConfigLo, uint32_t> {
 public:
  DEF_UNSHIFTED_FIELD(31, 12, address);
  // See `EncodeInboundWindowSize`.
  DEF_FIELD(4, 0, size);
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<RcBarConfigLo>(window <= 3 ? 0x402c + (window - 1) * 8
                                                          : 0x40d4 + (window - 4) * 8);
  }
};

class RcBarConfigHi : public hwreg::RegisterBase<RcBarConfigHi, uint32_t> {
 public:
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<RcBarConfigHi>(window <= 3 ? 0x4030 + (window - 1) * 8
                                                          : 0x40d8 + (window - 4) * 8);
  }
};

class RcConfigRetryTimeout : public hwreg::RegisterBase<RcConfigRetryTimeout, uint32_t> {
 public:
  static auto Get() { return hwreg::RegisterAddr<RcConfigRetryTimeout>(0x405c); }
};

class PcieCtrl : public hwreg::RegisterBase<PcieCtrl, uint32_t> {
 public:
  // PERST# deasserted.
  DEF_BIT(2, perstb);
  static auto Get() { return hwreg::RegisterAddr<PcieCtrl>(0x4064); }
};

class PcieStatus : public hwreg::RegisterBase<PcieStatus, uint32_t> {
 public:
  // Set if the controller is a root complex rather than an endpoint.
  DEF_BIT(7, port);
  DEF_BIT(5, dl_active);
  DEF_BIT(4, phy_link_up);
  static auto Get() { return hwreg::RegisterAddr<PcieStatus>(0x4068); }

  bool link_up() const { return dl_active() && phy_link_up(); }
};

class MiscRevision : public hwreg::RegisterBase<MiscRevision, uint32_t> {
 public:
  DEF_FIELD(15, 0, revision);
  static auto Get() { return hwreg::RegisterAddr<MiscRevision>(0x406c); }
};

// The CPU addresses an outbound window spans, in MiB: the low 12 bits.
class CpuToPcieMemWinBaseLimit : public hwreg::RegisterBase<CpuToPcieMemWinBaseLimit, uint32_t> {
 public:
  DEF_FIELD(31, 20, limit_mb);
  DEF_FIELD(15, 4, base_mb);
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<CpuToPcieMemWinBaseLimit>(0x4070 + window * 4);
  }
};

// The CPU addresses an outbound window spans, in MiB: the high bits.
class CpuToPcieMemWinBaseHi : public hwreg::RegisterBase<CpuToPcieMemWinBaseHi, uint32_t> {
 public:
  DEF_FIELD(7, 0, base_mb);
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<CpuToPcieMemWinBaseHi>(0x4080 + window * 8);
  }
};

class CpuToPcieMemWinLimitHi : public hwreg::RegisterBase<CpuToPcieMemWinLimitHi, uint32_t> {
 public:
  DEF_FIELD(7, 0, limit_mb);
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<CpuToPcieMemWinLimitHi>(0x4084 + window * 8);
  }
};

// The number of bits of a MiB number in `CpuToPcieMemWinBaseLimit`.
inline constexpr uint32_t kWindowMbLowBits = 12;

class MiscCtrl1 : public hwreg::RegisterBase<MiscCtrl1, uint32_t> {
 public:
  // Lets Vendor Defined Messages set the QoS of the inbound traffic.
  DEF_BIT(5, en_vdm_qos_control);
  static auto Get() { return hwreg::RegisterAddr<MiscCtrl1>(0x40a0); }
};

class UbusCtrl : public hwreg::RegisterBase<UbusCtrl, uint32_t> {
 public:
  DEF_BIT(19, ubus_pcie_reply_decerr_dis);
  DEF_BIT(13, ubus_pcie_reply_err_dis);
  static auto Get() { return hwreg::RegisterAddr<UbusCtrl>(0x40a4); }
};

// In clocks of 750 MHz.
class UbusTimeout : public hwreg::RegisterBase<UbusTimeout, uint32_t> {
 public:
  static auto Get() { return hwreg::RegisterAddr<UbusTimeout>(0x40a8); }
};

// The CPU address an inbound window ("BAR"), numbered from 1, maps to.
class UbusBarConfigRemapLo : public hwreg::RegisterBase<UbusBarConfigRemapLo, uint32_t> {
 public:
  DEF_UNSHIFTED_FIELD(31, 12, address);
  DEF_BIT(0, access_en);
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<UbusBarConfigRemapLo>(window <= 3 ? 0x40ac + (window - 1) * 8
                                                                 : 0x410c + (window - 4) * 8);
  }
};

class UbusBarConfigRemapHi : public hwreg::RegisterBase<UbusBarConfigRemapHi, uint32_t> {
 public:
  static auto Get(uint32_t window) {
    return hwreg::RegisterAddr<UbusBarConfigRemapHi>(window <= 3 ? 0x40b0 + (window - 1) * 8
                                                                 : 0x4110 + (window - 4) * 8);
  }
};

class AxiIntfCtrl : public hwreg::RegisterBase<AxiIntfCtrl, uint32_t> {
 public:
  DEF_BIT(13, en_rclk_qos_array_fix);
  DEF_BIT(12, en_qos_update_timing_fix);
  DEF_BIT(11, dis_qos_gating_in_master);
  DEF_BIT(7, reqfifo_en_qos_propagation);
  DEF_FIELD(5, 0, master_max_outstanding_requests);
  static auto Get() { return hwreg::RegisterAddr<AxiIntfCtrl>(0x416c); }
};

// The data that failed reads return.
class AxiReadErrorData : public hwreg::RegisterBase<AxiReadErrorData, uint32_t> {
 public:
  static auto Get() { return hwreg::RegisterAddr<AxiReadErrorData>(0x4170); }
};

class HardDebug : public hwreg::RegisterBase<HardDebug, uint32_t> {
 public:
  DEF_BIT(27, serdes_iddq);
  DEF_BIT(21, l1ss_enable);
  DEF_BIT(20, refclk_ovrd_out);
  DEF_BIT(16, refclk_ovrd_enable);
  DEF_BIT(3, perst_assert);
  DEF_BIT(1, clkreq_debug_enable);
  static auto Get() { return hwreg::RegisterAddr<HardDebug>(0x4304); }

  // Clears the CLKREQ# configuration (`PCIE_CLKREQ_MASK`).
  HardDebug& clear_clkreq() {
    return set_clkreq_debug_enable(false)
        .set_refclk_ovrd_enable(false)
        .set_refclk_ovrd_out(false)
        .set_l1ss_enable(false);
  }
};

// Selects the function whose configuration space appears at `kExtCfgDataOffset`.
class ExtCfgIndex : public hwreg::RegisterBase<ExtCfgIndex, uint32_t> {
 public:
  DEF_FIELD(27, 20, bus);
  DEF_FIELD(19, 15, device);
  DEF_FIELD(14, 12, function);
  static auto Get() { return hwreg::RegisterAddr<ExtCfgIndex>(0x9000); }
};

// The registers of the MIP (brcm,bcm2712-mip), the MSI controller of PCIe1 and PCIe2 on the
// BCM2712, from Linux's `drivers/irqchip/irq-bcm2712-mip.c`. They come in pairs with a bit per MSI:
// MSIs 0 to 31 in the first one (`index` 0), 32 to 63 in the second one (`index` 1).

// The number of MSIs of a MIP.
inline constexpr uint32_t kMipMsiCount = 64;
// The number of MSIs in each register of a pair.
inline constexpr uint32_t kMipMsisPerRegister = 32;

// Whether the MSIs are edges (set) or levels for the host (`MIP_INT_CFGL_HOST` and
// `MIP_INT_CFGH_HOST`).
class MipHostEdge : public hwreg::RegisterBase<MipHostEdge, uint32_t> {
 public:
  DEF_FIELD(31, 0, msis);
  static auto Get(uint32_t index) { return hwreg::RegisterAddr<MipHostEdge>(0x20 + index * 0x10); }
};

// Which MSIs are masked for the host (`MIP_INT_MASKL_HOST` and `MIP_INT_MASKH_HOST`).
class MipHostMask : public hwreg::RegisterBase<MipHostMask, uint32_t> {
 public:
  DEF_FIELD(31, 0, msis);
  static auto Get(uint32_t index) { return hwreg::RegisterAddr<MipHostMask>(0x40 + index * 0x10); }
};

// Which MSIs are masked for the VPU (`MIP_INT_MASKL_VPU` and `MIP_INT_MASKH_VPU`).
class MipVpuMask : public hwreg::RegisterBase<MipVpuMask, uint32_t> {
 public:
  DEF_FIELD(31, 0, msis);
  static auto Get(uint32_t index) { return hwreg::RegisterAddr<MipVpuMask>(0x60 + index * 0x10); }
};

// An entry of the MSI-X table of a device (PCI Local Bus r3.0, 6.8.2). The offsets are from the
// start of the entry.

// The size of an entry.
inline constexpr uint64_t kMsixEntrySize = 16;

class MsixMessageAddress : public hwreg::RegisterBase<MsixMessageAddress, uint32_t> {
 public:
  DEF_FIELD(31, 0, address);
  static auto Get() { return hwreg::RegisterAddr<MsixMessageAddress>(0x0); }
};

class MsixMessageUpperAddress : public hwreg::RegisterBase<MsixMessageUpperAddress, uint32_t> {
 public:
  DEF_FIELD(31, 0, address);
  static auto Get() { return hwreg::RegisterAddr<MsixMessageUpperAddress>(0x4); }
};

class MsixMessageData : public hwreg::RegisterBase<MsixMessageData, uint32_t> {
 public:
  DEF_FIELD(31, 0, data);
  static auto Get() { return hwreg::RegisterAddr<MsixMessageData>(0x8); }
};

class MsixVectorControl : public hwreg::RegisterBase<MsixVectorControl, uint32_t> {
 public:
  DEF_BIT(0, masked);
  static auto Get() { return hwreg::RegisterAddr<MsixVectorControl>(0xc); }
};

}  // namespace brcmstb_pcie

#endif  // SRC_DEVICES_PCI_DRIVERS_BRCMSTB_PCIE_REGISTERS_H_

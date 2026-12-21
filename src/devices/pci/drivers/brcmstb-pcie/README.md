# brcmstb-pcie

Driver for the root complex of the Broadcom STB PCIe controller (`brcm,bcm2712-pcie`) of the
BCM2712, the SoC of the Raspberry Pi 5. It brings up the controller and the link as Linux's
`drivers/pci/controller/pcie-brcmstb.c` does, then serves `fuchsia.hardware.pci.root` to the PCI
bus driver (`//src/devices/pci/drivers/pci`).

## Only RP1 is supported

The driver only supports PCIe2 with RP1, the southbridge of the Raspberry Pi 5, behind it. It
fails to start if another device is on the link. PCIe1, the external connector for NVMe drives
and the like, is disabled in the firmware's devicetree unless `config.txt` enables it
(`dtparam=pciex1`), and the rpi5 board driver only adds the enabled controllers.

This is a workaround for two limitations of the PCI bus driver, which a general driver can't work
around.

### The bus driver relies on firmware to set up the bridges

The bus driver doesn't assign bus numbers or bridge windows. It reads them from the bridges, and
fails on a bridge that firmware didn't set up:

* `Bridge::Init` rejects a bridge without a secondary bus number
  (`//src/devices/pci/drivers/pci/bridge.cc`).
* `Bridge::ParseBusWindowsLocked` and `Bridge::AllocateBridgeWindowsLocked` take the windows that
  are already in the bridge. Changing them is a TODO there (https://fxbug.dev/42105127).

On ACPI systems, firmware does this. On the Raspberry Pi 5, nothing does: Linux's PCI core
assigns the numbers and the windows itself, and the driver resets the controller anyway.

### The bus driver doesn't translate between CPU and PCI addresses

The bus driver uses the address `Root.GetAddressSpace` returns both to map a BAR
(`PciAllocation::CreateVmo` in `//src/devices/pci/drivers/pci/allocation.cc`) and to program
it (`Device::WriteBar` in `//src/devices/pci/drivers/pci/device.cc`). The outbound windows of
the controller translate addresses: on PCIe2, the CPU addresses `0x1f_0000_0000` and up are the
PCI addresses `0x0` and up.

## The workaround

* After the link is up, the driver sets up the root port as firmware would
  (`ConfigureRootPort`):
  * bus 0 to bus 1, with no bus behind bus 1;
  * the non-prefetchable window is the 32-bit outbound window, at the 1 MiB granularity of the
    bridge windows (`FindBarWindow`);
  * the I/O and prefetchable windows are disabled.
* `GetAddressSpace` takes the PCI address of the root port's window, and returns the matching CPU
  address. The bus driver maps the BARs at the CPU addresses, and writes the lower 32 bits to the
  BARs. Those are the PCI addresses because the window translates by a multiple of 4 GiB, which
  `FindBarWindow` checks.
* The configuration space is only served for the root port (00:00.0) and the device on the link
  (01:00.0).
* `CheckDownstreamDevice` stops the driver if the device on the link isn't RP1 (`1de4:0001`), or
  if it has a 64-bit BAR, which would get the upper half of the CPU address.

The 64-bit prefetchable outbound window is still programmed in the controller, as Linux does, but
isn't handed out.

## MSIs

The MSIs of PCIe2 go to a MIP (`brcm,bcm2712-mip`, the controller's `msi-parent`), which turns
them into GIC SPIs: a device writes the data of MSI n to the MIP's address, a PCI address that an
inbound window (the last `dma-ranges` entry) maps to the MIP's registers. The GIC of the BCM2712 has
no MSI frame, so the kernel can't allocate MSIs, and the driver runs the MIP itself, as Linux's
`irq-bcm2712-mip.c` does. The board driver passes the MIP's platform device, with its registers, as
the `mip` composite parent, and its devicetree properties in the metadata, the GIC interrupt of its
first MSI included (see the comment of `BrcmstbPcie`).

The driver creates the interrupts of the MSIs itself, from `fuchsia.kernel.IrqResource`, as the
PCI root drivers of crosvm and virt do. The platform bus can't pass them: a platform device has at
most 64 interrupts (`fuchsia.hardware.platform.bus/MAX_IRQ`), and it gets a node property for each,
on top of its own, so the 64 MSIs of a MIP exceed the 64 properties of a node
(`fuchsia.driver.framework/MAX_PROPERTY_COUNT`), and the platform device fails to be added.

* `AllocateMsi` reserves MSIs of the MIP, and hands out one end of an event pair as the
  allocation, rather than a kernel MSI allocation. The bus driver closes it when it disables the
  MSIs of the device, which releases them.
* `GetMsiHandle` hands out the GIC interrupt of the MSI. For MSI-X, it also sets the entry of the
  device's MSI-X table and unmasks it, as the kernel does for its MSIs. For MSI, the bus driver has
  set the capability up already.

Unlike the kernel's MSIs, the interrupts can't be masked in the device: they're masked in the GIC
only. They're edges, so an MSI that the device sends while its interrupt is being handled is
latched by the GIC rather than lost.

## What doesn't work

* Other devices, PCIe switches, and devices with 64-bit or prefetchable BARs. This rules out
  PCIe1. A proper fix belongs in the bus driver, which would need to assign the bus numbers and the
  bridge windows, and to translate addresses (for example with the offset of the window in the
  result of `GetAddressSpace`). It needs more research, and may be known or worked on upstream.
* Hot-plug. The bus driver doesn't support it either.
* MSIs without a MIP: PCIe0 has an MSI controller of its own instead.
* Legacy interrupts.
* DMA. The devices see RAM at `0x10_0000_0000` (the inbound windows), but the BTI hands out CPU
  addresses.
* The VDM QoS map (`brcm,vdm-qos-map` in the devicetree).

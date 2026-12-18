# Raspberry Pi 5 devicetrees

The devicetree blobs that the Raspberry Pi firmware passes to the kernel, which the
board driver's visitors are tested against (`rpi5-visitors-test`):

| File                          | Board                                  |
| ----------------------------- | -------------------------------------- |
| `bcm2712-rpi-5-b.dtb`         | Raspberry Pi 5, BCM2712 C1 stepping    |
| `bcm2712d0-rpi-5-b.dtb`       | Raspberry Pi 5, BCM2712 D0 stepping    |
| `bcm2712-rpi-500.dtb`         | Raspberry Pi 500 (D0 stepping)         |
| `bcm2712-rpi-cm5-cm5io.dtb`   | Compute Module 5 on the CM5 IO board   |

They are copied unmodified from the `boot/` directory of
https://github.com/raspberrypi/firmware at commit `65b6a5a78b5b` (2026-12-14,
"kernel: Bump to 6.18.68"), and are built from the devicetree sources of
https://github.com/raspberrypi/linux (`arch/arm64/boot/dts/broadcom`).

Those sources are licensed under GPL-2.0 (some files are dual-licensed
GPL-2.0 OR MIT). The license of these blobs needs to be reviewed before this
directory is upstreamed.

To see what a blob contains:

```sh
prebuilt/third_party/dtc/linux-x64/dtc -I dtb -O dts bcm2712-rpi-5-b.dtb
```

# Raspberry Pi 5 bring-up

Local notes for the `rpi5` branch, not for upstreaming.

## Configure

```sh
fx set bringup.rpi5 --args=bazel_auto_refresh_compdb=true
```

This builds in `out/bringup.rpi5-balanced` (`out/default` links to it).

- `bazel_auto_refresh_compdb` adds the compile commands of Bazel-built code
  (e.g. the `rpi5` board driver) to `compile_commands.json` after each Bazel
  action runs, and keeps them when `fx gen` rewrites the file. Entries for a
  Bazel target appear once its action has run, so build after the first
  `fx set`. It adds a few seconds per Bazel action.
- In the devcontainer, `fx set` enables ccache on its own (`CCACHE_DIR` is set).

To enable the compile commands refresh in an existing build directory, add
`bazel_auto_refresh_compdb = true` with `fx args`.

Rust code (e.g. `brcmstb-gpio`) is covered by `rust-project.json` instead,
which `fx gen` always regenerates.

## Build

```sh
fx build //build/images
```

## Run

### Hardware (netboot)

```sh
boards/rpi5/netboot/deploy.sh   # stages into $TFTP_DIR, default /tftpboot
```

This copies the boot shim, the ZBI, `config.txt` and `cmdline.txt`. The TFTP
directory must also have the board DTBs (`bcm2712*-rpi-5-b.dtb`) from the
Raspberry Pi firmware's boot directory. The kernel console is the debug UART
(uart10, the 3-pin connector).

### QEMU

QEMU doesn't emulate the Raspberry Pi 5 SoC, but it boots the image far enough
to check that the board driver and drivers bind. `brcmstb-gpio` binds but then
fails to start, because QEMU's devicetree has no BCM2712 pin controllers:

```sh
pb=out/bringup.rpi5-balanced/obj/products/bringup/product_bundle.rpi5/product_bundle
setsid -w fx qemu -a arm64 --no-kvm -z $pb/system_a/fuchsia.zbi \
  -t $pb/system_a/linux-arm64-boot-shim.bin -c kernel.halt-on-panic=false
```

## Test

```sh
fx test rpi5-bind_test brcmstb-gpio-bind_test
fx test --host uart-unittests boot-shim-devicetree-unittests devicetree-tests
```

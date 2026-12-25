#!/bin/bash
# Copyright 2026 The Fuchsia Authors. All rights reserved.
# Use of this source code is governed by a BSD-style license that can be
# found in the LICENSE file.

## Stage a Raspberry Pi 5 netboot payload for TFTP or HTTP boot.
##
## usage: boards/rpi5/netboot/deploy.sh [--product NAME] [--http [--key PEM]] [DIR]
##
## Takes the boot shim and ZBI of an assembled rpi5 product bundle from the
## current fx build directory, plus config.txt and cmdline.txt from this
## directory.
##
## TFTP (default): copies them into DIR (default: $TFTP_DIR, else /tftpboot).
## Other files in DIR, such as the board DTBs (bcm2712*-rpi-5-b.dtb, from the
## Raspberry Pi firmware's boot directory), are left alone.
##
## HTTP (--http): packs them, with the board DTBs found in DIR, into a FAT32
## image DIR/boot.img, and signs it into DIR/boot.sig. DIR defaults to
## $HTTP_DIR. Serve DIR's parent over HTTP, and point the EEPROM at it:
##   BOOT_ORDER=0xf7, HTTP_HOST=<server>, HTTP_PORT=<port>,
##   HTTP_PATH=<basename of DIR>
## The bootloader only accepts a signed image, so the EEPROM config must
## carry the public half of the key (rpi-eeprom-config -p). The 1 MB/s TFTP
## transfers of the bootloader time out on a core-sized ZBI; HTTP doesn't.
## Needs mtools (mcopy).
##
##   --product NAME  Product bundle to deploy. Default: bringup.rpi5
##   --http          Build a signed HTTP boot image instead of TFTP files.
##   --key PEM       RSA-2048 private key to sign boot.img with.
##                   Default: $RPI5_BOOT_KEY
##
## Build the image first, e.g.:
##   fx set bringup.rpi5 && fx build //build/images

set -o errexit -o pipefail

readonly SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"
source "${SCRIPT_DIR}/../../../tools/devshell/lib/vars.sh"
fx-config-read

product="bringup.rpi5"
http=false
key="${RPI5_BOOT_KEY:-}"
dest=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h | --help)
      sed -n 's/^## \{0,1\}//p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    --product)
      product="$2"
      shift 2
      ;;
    --http)
      http=true
      shift
      ;;
    --key)
      key="$2"
      shift 2
      ;;
    -*)
      fx-error "Unknown option: $1"
      exit 1
      ;;
    *)
      dest="$1"
      shift
      ;;
  esac
done

if [[ -z "${dest}" ]]; then
  if "${http}"; then
    dest="${HTTP_DIR:-}"
  else
    dest="${TFTP_DIR:-/tftpboot}"
  fi
fi
if [[ -z "${dest}" ]]; then
  fx-error "No HTTP dir. Pass DIR or set \$HTTP_DIR."
  exit 1
fi
if [[ ! -d "${dest}" || ! -w "${dest}" ]]; then
  fx-error "Dir '${dest}' does not exist or is not writable."
  exit 1
fi
if "${http}"; then
  if [[ -z "${key}" || ! -r "${key}" ]]; then
    fx-error "HTTP boot images must be signed: pass --key or set" \
      "\$RPI5_BOOT_KEY to a readable RSA-2048 private key."
    exit 1
  fi
  if ! command -v mcopy >/dev/null; then
    fx-error "mcopy not found. Install mtools."
    exit 1
  fi
  mkfs_msdosfs="${HOST_OUT_DIR}/mkfs-msdosfs"
  if [[ ! -x "${mkfs_msdosfs}" ]]; then
    fx-error "${mkfs_msdosfs} not found. Run: fx build"
    exit 1
  fi
fi

pb_rel="$(fx-command-run jq -r --arg name "${product}" \
  '.[] | select(.name == $name) | .path' \
  "${FUCHSIA_BUILD_DIR}/product_bundles.json")"
if [[ -z "${pb_rel}" ]]; then
  fx-error "Product bundle '${product}' not found in ${FUCHSIA_BUILD_DIR}." \
    "Run: fx set ${product} && fx build //build/images"
  exit 1
fi
pb="${FUCHSIA_BUILD_DIR}/${pb_rel}"

# Paths of slot A images, by name, relative to the product bundle.
function pb-image {
  local path
  path="$(fx-command-run jq -r --arg name "$1" \
    '.system_a[]? | select(.name == $name) | .path' \
    "${pb}/product_bundle.json")"
  if [[ -z "${path}" || ! -f "${pb}/${path}" ]]; then
    fx-error "Image '$1' not found in ${pb}. Is the build up to date?"
    exit 1
  fi
  echo "${pb}/${path}"
}

# Destination file name -> source file. The names must match config.txt.
declare -A files=(
  ["fuchsia.zbi"]="$(pb-image zircon-a)"
  ["linux-arm64-boot-shim.bin"]="$(pb-image qemu-kernel)"
  ["config.txt"]="${SCRIPT_DIR}/config.txt"
  ["cmdline.txt"]="${SCRIPT_DIR}/cmdline.txt"
)

# Installs $1 as ${dest}/$2. The rename means that a Pi booting mid-deploy
# never reads a partial file.
function install-file {
  cp -L "$1" "${dest}/.$2.tmp"
  chmod 0644 "${dest}/.$2.tmp"
  mv -f "${dest}/.$2.tmp" "${dest}/$2"
  printf '  %-28s %10s bytes\n' "$2" "$(stat -c %s "${dest}/$2")"
}

dtbs=("${dest}"/bcm2712*-rpi-5-b.dtb)
if [[ ! -f "${dtbs[0]}" ]]; then
  dtbs=()
  fx-warn "No bcm2712*-rpi-5-b.dtb in ${dest}. Copy the board DTBs from the" \
    "Raspberry Pi firmware's boot directory."
  if "${http}"; then
    # The firmware reads the DTB from boot.img, so there's no later fix.
    exit 1
  fi
fi

if ! "${http}"; then
  for name in "${!files[@]}"; do
    install-file "${files[${name}]}" "${name}"
  done
  echo "Deployed ${product} to ${dest}. Power-cycle the Pi to netboot."
  exit 0
fi

# The image is FAT32 with no partition table, as boot_ramdisk wants. FAT32
# needs at least 65525 clusters, so use 512-byte ones and at least 40 MiB.
# On top of the files, leave room for the two FATs (4 bytes per cluster each)
# plus some slack, and round up to whole MiB.
readonly MiB=$((1024 * 1024))
payload=0
for file in "${files[@]}" "${dtbs[@]}"; do
  payload=$((payload + $(stat -L -c %s "${file}")))
done
size=$(((payload + payload / 50 + 4 * MiB + MiB - 1) / MiB * MiB))
if ((size < 40 * MiB)); then
  size=$((40 * MiB))
fi
# boot_ramdisk documents "180 MB" as the most the bootloader loads.
if ((size > 180 * 1000 * 1000)); then
  fx-warn "boot.img is $((size / MiB)) MiB; the bootloader may refuse" \
    "ramdisks over 180 MB."
fi

tmp="$(mktemp -d "${dest}/.deploy.XXXXXX")"
trap 'rm -rf "${tmp}"' EXIT
img="${tmp}/boot.img"
"${mkfs_msdosfs}" -F 32 -c 1 -L FUCHSIA -O Fuchsia -C "${size}" "${img}" \
  >/dev/null
for name in "${!files[@]}"; do
  MTOOLS_SKIP_CHECK=1 mcopy -i "${img}" -Q "${files[${name}]}" "::/${name}"
done
for dtb in "${dtbs[@]}"; do
  MTOOLS_SKIP_CHECK=1 mcopy -i "${img}" -Q "${dtb}" "::/$(basename "${dtb}")"
done

# boot.sig, in the format of rpi-eeprom-digest -k: the SHA-256 of the image, a
# timestamp, and an RSA-2048 PKCS#1 v1.5 signature over SHA-256 of the image.
openssl dgst -sha256 -sign "${key}" -out "${tmp}/sig.bin" "${img}"
openssl pkey -in "${key}" -pubout -out "${tmp}/pub.pem"
openssl dgst -sha256 -verify "${tmp}/pub.pem" -signature "${tmp}/sig.bin" \
  "${img}" >/dev/null
{
  sha256sum "${img}" | awk '{print $1}'
  # Not $SOURCE_DATE_EPOCH, which fx pins to 1980.
  echo "ts: $(date -u +%s)"
  echo "rsa2048: $(od -A n -v -t x1 "${tmp}/sig.bin" | tr -d ' \n')"
} >"${tmp}/boot.sig"

# Image before signature: a Pi fetching in between sees a mismatch, fails the
# check and retries, rather than booting an unchecked image.
install-file "${img}" boot.img
install-file "${tmp}/boot.sig" boot.sig
echo "Deployed ${product} to ${dest}/boot.img. Power-cycle the Pi to netboot."

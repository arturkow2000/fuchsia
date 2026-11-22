#!/bin/bash
# Copyright 2026 The Fuchsia Authors. All rights reserved.
# Use of this source code is governed by a BSD-style license that can be
# found in the LICENSE file.

## Stage a Raspberry Pi 5 netboot payload into a TFTP directory.
##
## usage: boards/rpi5/netboot/deploy.sh [--product NAME] [TFTP_DIR]
##
## Copies the boot shim and ZBI of an assembled rpi5 product bundle from the
## current fx build directory, plus config.txt and cmdline.txt from this
## directory, into TFTP_DIR (default: $TFTP_DIR, else /tftpboot). Other files
## in TFTP_DIR, such as the board DTBs (bcm2712*-rpi-5-b.dtb, from the
## Raspberry Pi firmware's boot directory), are left alone.
##
##   --product NAME  Product bundle to deploy. Default: bringup.rpi5
##
## Build the image first, e.g.:
##   fx set bringup.rpi5 && fx build //build/images

set -o errexit -o pipefail

readonly SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"
source "${SCRIPT_DIR}/../../../tools/devshell/lib/vars.sh"
fx-config-read

product="bringup.rpi5"
dest="${TFTP_DIR:-/tftpboot}"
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

if [[ ! -d "${dest}" || ! -w "${dest}" ]]; then
  fx-error "TFTP dir '${dest}' does not exist or is not writable."
  exit 1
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

for name in "${!files[@]}"; do
  # Copy then rename, so a Pi booting mid-deploy never reads a partial file.
  cp -L "${files[${name}]}" "${dest}/.${name}.tmp"
  chmod 0644 "${dest}/.${name}.tmp"
  mv -f "${dest}/.${name}.tmp" "${dest}/${name}"
  printf '  %-28s %10s bytes\n' "${name}" "$(stat -c %s "${dest}/${name}")"
done

if ! compgen -G "${dest}/bcm2712*-rpi-5-b.dtb" >/dev/null; then
  fx-warn "No bcm2712*-rpi-5-b.dtb in ${dest}. Copy the board DTBs from the" \
    "Raspberry Pi firmware's boot directory."
fi

echo "Deployed ${product} to ${dest}. Power-cycle the Pi to netboot."

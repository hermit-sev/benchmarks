#!/bin/bash
# Build a gzip'd cpio initramfs with an application folder for minimal-Linux guests.
#
# Usage: build-app-folder-minimal-initrd.sh <shim-binary> <app-folder-dir> <output.img> <guest-mount-name>

set -euo pipefail

shim=$1
app_folder=$2
out=$3
guest_mount=$4

script_dir=$(cd "$(dirname "$0")" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

bash "$script_dir/stage-minimal-linux-init-shimrd.sh" "$shim" "$app_folder" "$stage" "$guest_mount"
mkdir -p "$(dirname "$out")"

# Directories must precede their contents in the cpio stream.
(cd "$stage" && find . -print0 | sort -z | cpio --null -o --quiet --format=newc) | gzip -1 -n > "$out"

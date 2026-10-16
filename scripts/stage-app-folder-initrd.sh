#!/bin/bash
# Stage a minimal-Linux initramfs root: PID-1 shim and application folder tree.
#
# Usage: stage-app-folder-initrd.sh <shim-binary> <app-folder-dir> <stage-dir> <guest-mount-name>
#   guest-mount-name — directory under stage (e.g. python-root → /python-root in the initramfs)

set -euo pipefail

shim=$1
app_folder_src=$2
stage=$3
guest_mount=$4

if [[ ! -x "$shim" ]]; then
	echo "$0: shim not executable: $shim" >&2
	exit 1
fi
if [[ ! -d "$app_folder_src" ]]; then
	echo "$0: application folder not found: $app_folder_src" >&2
	exit 1
fi
if [[ ! -e "$app_folder_src/bin" ]]; then
	echo "$0: application folder missing bin/: $app_folder_src" >&2
	exit 1
fi
if [[ -z "$guest_mount" || "$guest_mount" == /* ]]; then
	echo "$0: guest-mount-name must be a relative path segment (e.g. python-root)" >&2
	exit 1
fi

mkdir -p "$stage"
cp -f "$shim" "$stage/init"
chmod 755 "$stage/init"
mkdir -p "$stage/$guest_mount"
sync "$app_folder_src" 2>/dev/null || sync
# tmpfs rejects cp -a metadata; tar preserves file content and mode bits.
# Static archives are of no use without a linker in the guest.
tar -C "$app_folder_src" --exclude='*.a' -cf - . | tar -C "$stage/$guest_mount" -xf -
while IFS= read -r -d '' src; do
	rel="${src#"$app_folder_src"/}"
	rel="${rel#./}"
	chmod +x "$stage/$guest_mount/$rel"
done < <(find "$app_folder_src" -type f -perm -111 ! -name '*.a' -print0)

# Minimal initramfs has no system libc; bundle the loader and deps for the interpreter.
script_dir=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=scripts/bundle-dynamic-libs.sh
source "$script_dir/bundle-dynamic-libs.sh"
for candidate in "$app_folder_src/bin/python3.11" "$app_folder_src/bin/python3"; do
	if [[ -x "$candidate" ]]; then
		bundle_dynamic_libs "$candidate" "$stage"
		break
	fi
done

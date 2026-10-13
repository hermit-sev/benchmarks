#!/bin/bash
# Build a Hermit image: gzip'd ustar archive of a hermit.toml and an application folder tree.
#
# Usage: build-hermit-image.sh <app-folder-dir> <guest-mount-name> <kernel> <output.hermit>
#   guest-mount-name — directory the tree appears at in the guest (e.g. python-root → /python-root)
#   kernel           — kernel ELF, relative to the app folder (e.g. bin/python3.11)

set -euo pipefail

tree=$1
guest_mount=$2
kernel=$3
out=$4

if [[ ! -f "$tree/$kernel" ]]; then
	echo "$0: kernel not found: $tree/$kernel" >&2
	exit 1
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

ln -s "$(realpath "$tree")" "$stage/$guest_mount"
cat > "$stage/hermit.toml" <<EOF
version = "1"
kernel = "$guest_mount/$kernel"

[input]
kernel_args = []
app_args = []
EOF

mkdir -p "$(dirname "$out")"

# Hermit's tar reader only supports regular files with ustar names, so symlinks and
# directories are left out and hard links dereferenced. Static archives are of no use
# without a linker in the guest.
(
	cd "$stage"
	find -H hermit.toml "$guest_mount" -type f ! -name '*.a' -print0 \
		| sort -z \
		| tar --create --file=- --format=ustar --null --no-recursion \
			--dereference --hard-dereference --files-from=-
) | gzip -1 -n > "$out"

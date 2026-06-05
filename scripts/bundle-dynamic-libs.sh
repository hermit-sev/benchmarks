#!/bin/bash
# Copy the dynamic linker and shared libraries required by a binary into a staging root.
#
# Usage: bundle-dynamic-libs.sh <binary> <dest-root>
#   dest-root — staging prefix; libs are placed at <dest-root><absolute-path>

bundle_dynamic_libs() {
	local bin=$1
	local dest_root=$2

	[[ -x "$bin" ]] || return 0

	local interp
	interp=$(readelf -l "$bin" 2>/dev/null | sed -n 's/.*interpreter \(.*\)]/\1/p')
	if [[ -n "$interp" && -f "$interp" ]]; then
		local dest="$dest_root$interp"
		mkdir -p "$(dirname "$dest")"
		cp -L "$interp" "$dest"
	fi

	while IFS= read -r lib; do
		[[ -f "$lib" ]] || continue
		local dest="$dest_root$lib"
		mkdir -p "$(dirname "$dest")"
		cp -L "$lib" "$dest"
	done < <(
		ldd "$bin" 2>/dev/null | awk '
			/=> \// { print $3; next }
			/^[[:space:]]*\// { print $1; next }
		'
	)
}

#!/bin/bash
# Customize a Linux disk image for benchmark guests.
#
# Usage:
#   virt-customize.sh IMAGE SERVICE_FILE [APP_FOLDER_DIR] [APP_FOLDER_DIR_TARGET]
#   virt-customize.sh IMAGE BENCHMARK_BINARY SERVICE_FILE [APP_FOLDER_DIR] [APP_FOLDER_DIR_TARGET]
#
# When BENCHMARK_BINARY is "-", no /usr/local/bin/benchmark is installed.
# APP_FOLDER_DIR, if set, is unpacked to /APP_FOLDER_DIR_TARGET via virt-customize --tar-in.

set -euo pipefail

image=$1
shift

if [[ $# -eq 0 ]]; then
	echo "Usage: $0 IMAGE SERVICE_FILE [APP_FOLDER_DIR]" >&2
	echo "       $0 IMAGE BENCHMARK_BINARY SERVICE_FILE [APP_FOLDER_DIR]" >&2
	exit 1
fi

if [[ -f "$1" && "$1" == *.service ]]; then
	benchmark="-"
	service=$1
	shift
	app_folder=${1:-}
	app_folder_dir_target=${2:-}
elif [[ $# -ge 2 ]]; then
	benchmark=$1
	service=$2
	shift 2
	app_folder=${1:-}
	app_folder_dir_target=${2:-}
else
	echo "Usage: $0 IMAGE SERVICE_FILE [APP_FOLDER_DIR]" >&2
	echo "       $0 IMAGE BENCHMARK_BINARY SERVICE_FILE [APP_FOLDER_DIR]" >&2
	exit 1
fi

args=(-a "$image")

if [[ -n "$benchmark" && "$benchmark" != "-" ]]; then
	args+=(--upload "$benchmark:/usr/local/bin/benchmark")
fi

if [[ -n "$app_folder" ]]; then
	if [[ ! -d "$app_folder" ]]; then
		echo "$0: application folder not found: $app_folder" >&2
		exit 1
	fi
	if [[ -z "$app_folder_dir_target" ]]; then
		echo "$0: APP_FOLDER_DIR_TARGET required with APP_FOLDER_DIR" >&2
		exit 1
	fi
	if [[ ! -e "$app_folder/bin" ]]; then
		echo "$0: application folder missing bin/: $app_folder" >&2
		exit 1
	fi

	stage=$(mktemp -d)
	trap 'rm -rf "$stage"' EXIT

	# Flush app-folder writers before packing (avoids stale NFS reads right after build.sh).
	sync "$app_folder" 2>/dev/null || sync

	# Pack directly from the source tree; tar preserves modes without a tmpfs cp step.
	tar -C "$app_folder" --numeric-owner -cf "$stage/app.tar" .

	echo "$0: packing $app_folder_dir_target tree ($(du -sh "$app_folder" | awk '{print $1}'))" >&2
	args+=(
		--run-command "rm -rf /$app_folder_dir_target"
		--mkdir "/$app_folder_dir_target"
		--tar-in "$stage/app.tar:/$app_folder_dir_target"
	)
fi

args+=(
	--upload "$service:/etc/systemd/system/benchmark.service"
	--run-command 'systemctl enable benchmark.service'
	--run-command 'systemctl disable firewalld.service 2>/dev/null || true'
	--run-command 'systemctl mask snapd.service snapd.socket snapd.seeded.service'
)

virt-customize "${args[@]}"

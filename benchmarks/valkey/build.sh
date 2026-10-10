#!/bin/bash
set -euo pipefail

CONTAINER_RUNTIME=${CONTAINER_RUNTIME:-podman}

MODE=""
OUTDIR=""
LIBHERMIT=""

usage() {
	echo "Usage: $0 (--hermit|--linux|--benchmark) [--libhermit FILE] --outdir PATH" >&2
	exit 1
}

while [[ $# -gt 0 ]]; do
	case "$1" in
	--hermit | --linux | --benchmark)
		if [[ -n "$MODE" ]]; then
			echo "$0: --hermit, --linux and --benchmark are mutually exclusive" >&2
			exit 1
		fi
		MODE="${1#--}"
		shift
		;;
	--libhermit)
		if [[ -z "${2:-}" ]]; then
			echo "$0: --libhermit requires a filename" >&2
			exit 1
		fi
		LIBHERMIT="$2"
		shift 2
		;;
	--outdir)
		if [[ -z "${2:-}" ]]; then
			echo "$0: --outdir requires a path" >&2
			exit 1
		fi
		OUTDIR="$2"
		shift 2
		;;
	*)
		usage
		;;
	esac
done

if [[ -z "$MODE" ]]; then
	echo "$0: specify --hermit, --linux or --benchmark" >&2
	exit 1
fi

if [[ -z "$OUTDIR" ]]; then
	echo "$0: --outdir is required" >&2
	exit 1
fi

build_args=()
case "$MODE" in
hermit)
	if [[ -z "$LIBHERMIT" ]]; then
		echo "$0: --libhermit is required with --hermit" >&2
		exit 1
	fi
	if [[ ! -f "$LIBHERMIT" ]]; then
		echo "$0: $LIBHERMIT not found (build libhermit first)" >&2
		exit 1
	fi
	DOCKERFILE=valkey-hermit.dockerfile
	IMAGE=hermit-valkey
	build_args=(--build-arg "LIBHERMIT=${LIBHERMIT}")
	;;
linux)
	DOCKERFILE=valkey-linux.dockerfile
	IMAGE=linux-valkey
	;;
benchmark)
	DOCKERFILE=valkey-benchmark.dockerfile
	IMAGE=valkey-benchmark
	;;
esac

rm -rf "$OUTDIR"
mkdir -p "$OUTDIR"

${CONTAINER_RUNTIME} build -f "$DOCKERFILE" -t "$IMAGE" "${build_args[@]}" .

# Tar streaming avoids container copy metadata/content issues on overlay-backed trees.
${CONTAINER_RUNTIME} run --rm --entrypoint tar "$IMAGE" -C /valkey-root -cf - . \
	| tar -C "$OUTDIR" -xf -

sync "$OUTDIR" 2>/dev/null || sync

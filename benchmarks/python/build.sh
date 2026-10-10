#!/bin/bash
set -e

CONTAINER_RUNTIME=${CONTAINER_RUNTIME:-podman}

USE_HERMIT=false
USE_LINUX=false
SNAPSHOT=false
OUTDIR=""
LIBHERMIT=""

while [[ $# -gt 0 ]]; do
	case "$1" in
	--hermit)
		USE_HERMIT=true
		shift
		;;
	--linux)
		USE_LINUX=true
		shift
		;;
	--snapshot)
		SNAPSHOT=true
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
		echo "Usage: $0 (--hermit|--linux) [--snapshot] [--libhermit FILE] [--outdir PATH]" >&2
		exit 1
		;;
	esac
done

if $USE_HERMIT && $USE_LINUX; then
	echo "$0: --hermit and --linux are mutually exclusive" >&2
	exit 1
fi

if ! $USE_HERMIT && ! $USE_LINUX; then
	echo "$0: specify --hermit or --linux" >&2
	exit 1
fi

if [[ -n "$OUTDIR" && "${OUTDIR: -1}" != "/" ]]; then
	OUTDIR="${OUTDIR}/"
fi

if $SNAPSHOT && ! $USE_HERMIT; then
	echo "$0: --snapshot is only supported with --hermit" >&2
	exit 1
fi

if $USE_HERMIT; then
	if [[ -z "$LIBHERMIT" ]]; then
		echo "$0: --libhermit is required with --hermit" >&2
		exit 1
	fi
	if [[ ! -f "$LIBHERMIT" ]]; then
		echo "$0: $LIBHERMIT not found (build libhermit first)" >&2
		exit 1
	fi

	if $SNAPSHOT; then
		IMAGE=hermit-snapshot-python-numpy
		PYTHON_VARIANT=hermit-snapshot
	else
		IMAGE=hermit-python-numpy
		PYTHON_VARIANT=hermit
	fi
	DOCKERFILE=python-hermit-arch.dockerfile
	TARGET=hermit_python_numpy
	build_args=(--build-arg "LIBHERMIT=${LIBHERMIT}" --build-arg "PYTHON_VARIANT=${PYTHON_VARIANT}")
else
	DOCKERFILE=python-linux.dockerfile
	IMAGE=linux-python-numpy
	TARGET=python_numpy
	build_args=()
fi

if [[ -n "$OUTDIR" ]]; then
	PYTHON_ROOT="${OUTDIR%/}"
else
	echo "$0: --outdir is required" >&2
	exit 1
fi

${CONTAINER_RUNTIME} build -f "$DOCKERFILE" -t "$IMAGE" --target "$TARGET" "${build_args[@]}" .
rm -rf "$PYTHON_ROOT"
mkdir -p "$PYTHON_ROOT"
# Tar stream avoids docker cp metadata/content issues on overlay-backed trees.
${CONTAINER_RUNTIME} run --rm --entrypoint tar "$IMAGE" -C /python-root -cf - . \
	| tar -C "$PYTHON_ROOT" -xf -
cp bench.py "$PYTHON_ROOT"

# Flush writers before make packs this tree (needed on NFS/Lustre).
sync "$PYTHON_ROOT" 2>/dev/null || sync

#!/bin/bash
set -e

CONTAINER_RUNTIME=${CONTAINER_RUNTIME:-podman}

PLATFORM=hermit
USE_HERMIT=false
USE_LINUX=false
SNAPSHOT=false
OUTDIR=""

while [[ $# -gt 0 ]]; do
	case "$1" in
	--hermit)
		USE_HERMIT=true
		PLATFORM=hermit
		shift
		;;
	--linux)
		USE_LINUX=true
		PLATFORM=linux
		shift
		;;
	--snapshot)
		SNAPSHOT=true
		shift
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
		echo "Usage: $0 [--hermit|--linux] [--snapshot] [--outdir PATH]" >&2
		exit 1
		;;
	esac
done

if $USE_HERMIT && $USE_LINUX; then
	echo "$0: --hermit and --linux are mutually exclusive" >&2
	exit 1
fi

if [[ -n "$OUTDIR" && "${OUTDIR: -1}" != "/" ]]; then
	OUTDIR="${OUTDIR}/"
fi

if $SNAPSHOT && [[ "$PLATFORM" != hermit ]]; then
	echo "$0: --snapshot is only supported with --hermit" >&2
	exit 1
fi

case "$PLATFORM" in
hermit)
	if $SNAPSHOT; then
		DOCKERFILE=numpy-hermit-arch.dockerfile
		IMAGE=hermit-snapshot-python-numpy
		TARGET=hermit_snapshot_python_numpy
	else
		DOCKERFILE=numpy-hermit-arch.dockerfile
		IMAGE=hermit-python-numpy
		TARGET=hermit_python_numpy
	fi
	;;
linux)
	DOCKERFILE=numpy-linux.dockerfile
	IMAGE=linux-python-numpy
	TARGET=python_numpy
	;;
esac

# With --outdir, install the container tree directly into that directory (no extra python-root/ level).
if [[ -n "$OUTDIR" ]]; then
	PYTHON_ROOT="${OUTDIR%/}"
else
	if [[ "$PLATFORM" == hermit ]] && $SNAPSHOT; then
		PYTHON_ROOT="python-root-snapshot"
	else
		PYTHON_ROOT="python-root"
	fi
fi

LIBHERMIT="${LIBHERMIT:-libhermit.a}"
if [[ ! -f "$LIBHERMIT" ]]; then
	echo "$0: $LIBHERMIT not found (build libhermit first)" >&2
	exit 1
fi
cp "$LIBHERMIT" libhermit.a

${CONTAINER_RUNTIME} build -f "$DOCKERFILE" -t "$IMAGE" --target "$TARGET" .
cid=$(${CONTAINER_RUNTIME} create "$IMAGE")
rm -rf "$PYTHON_ROOT"
mkdir -p "$PYTHON_ROOT"
${CONTAINER_RUNTIME} cp "$cid":/python-root/. "$PYTHON_ROOT/"
${CONTAINER_RUNTIME} rm "$cid"
cp bench.py "$PYTHON_ROOT"

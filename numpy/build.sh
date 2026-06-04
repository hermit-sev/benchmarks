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
		PYTHON_ROOT="${OUTDIR}python-root-snapshot"
		DOCKERFILE=numpy-hermit-arch.dockerfile
		IMAGE=hermit-snapshot-python-numpy
		TARGET=hermit_snapshot_python_numpy
	else
		PYTHON_ROOT="${OUTDIR}python-root"
		DOCKERFILE=numpy-hermit-arch.dockerfile
		IMAGE=hermit-python-numpy
		TARGET=hermit_python_numpy
	fi
	;;
linux)
	PYTHON_ROOT="${OUTDIR}python-root"
	DOCKERFILE=numpy-linux.dockerfile
	IMAGE=linux-python-numpy
	TARGET=python_numpy
	;;
esac

${CONTAINER_RUNTIME} build -f "$DOCKERFILE" -t "$IMAGE" --target "$TARGET" .
cid=$(${CONTAINER_RUNTIME} create "$IMAGE")
rm -rf "$PYTHON_ROOT"
${CONTAINER_RUNTIME} cp "$cid":/python-root "$PYTHON_ROOT"
${CONTAINER_RUNTIME} rm "$cid"
cp bench.py "$PYTHON_ROOT"

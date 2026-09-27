# FROM ghcr.io/zyuiop/hermit-gcc:x86_64 AS builder
FROM ubuntu:24.04 AS builder
RUN apt update && apt install -y gcc make pkg-config

ENV CC="gcc"
ENV CFLAGS="-DAF_UNIX=99 -DAF_LOCAL=99 -DTIOCGWINSZ=0x5413"
ENV DEB_HOST_GNU_TYPE="x86_64"
ENV JEMALLOC_CONFIGURE_OPTS="--disable-syscall"

WORKDIR /valkey
COPY valkey /valkey

RUN make distclean
RUN make valkey-benchmark MALLOC=libc
RUN install -Dm755 src/valkey-benchmark /valkey-root/bin/valkey-benchmark
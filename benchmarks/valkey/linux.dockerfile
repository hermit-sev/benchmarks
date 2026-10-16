FROM ubuntu:24.04 AS builder
RUN apt update && apt install -y gcc make pkg-config

ENV CC="gcc"
ENV CFLAGS="-DAF_UNIX=99 -DAF_LOCAL=99 -DTIOCGWINSZ=0x5413"
ENV LDFLAGS="-static"
ENV DEB_HOST_GNU_TYPE="x86_64"
ENV JEMALLOC_CONFIGURE_OPTS="--disable-syscall"

WORKDIR /valkey
COPY valkey /valkey

RUN make distclean
RUN make valkey-server MALLOC=libc
RUN install -Dm755 -s src/valkey-server /valkey-root/bin/valkey-server
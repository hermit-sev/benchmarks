# FROM ghcr.io/zyuiop/hermit-gcc:x86_64 AS builder
FROM ghcr.io/hermit-os/hermit-gcc:x86_64-dev AS builder

ENV CC="gcc"
ENV CFLAGS="-DAF_UNIX=99 -DAF_LOCAL=99 -DTIOCGWINSZ=0x5413"
ENV DEB_HOST_GNU_TYPE="x86_64"
ENV JEMALLOC_CONFIGURE_OPTS="--disable-syscall"

WORKDIR /valkey
COPY valkey /valkey

RUN make distclean
RUN make valkey-benchmark MALLOC=libc

FROM scratch
COPY --from=builder /valkey/src/valkey-benchmark /
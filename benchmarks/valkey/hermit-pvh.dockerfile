FROM ghcr.io/hermit-os/hermit-gcc:x86_64 AS builder

ENV CC="x86_64-hermit-gcc"
ENV CFLAGS="-DAF_UNIX=99 -DAF_LOCAL=99 -DTIOCGWINSZ=0x5413 -D_DEFAULT_SOURCE= -fno-pie"
ENV LDFLAGS="-L/hermit -Wl,--as-needed -Wl,--no-undefined -no-pie -static -Wl,--whole-archive -Wl,--start-group /hermit/libhermit.a -Wl,--end-group -Wl,--no-whole-archive -pthread"
ENV DEB_HOST_GNU_TYPE="x86_64-hermit"
ENV JEMALLOC_CONFIGURE_OPTS="--disable-syscall"

ARG LIBHERMIT=libhermit.a

WORKDIR /valkey
COPY valkey /valkey
ADD $LIBHERMIT /hermit/libhermit.a

RUN make distclean
RUN make valkey-server MALLOC=libc
RUN install -Dm755 -s --strip-program=x86_64-hermit-strip src/valkey-server /valkey-root/bin/valkey-server

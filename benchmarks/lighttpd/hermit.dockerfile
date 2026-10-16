FROM ghcr.io/hermit-os/hermit-gcc:x86_64 AS build_base
RUN apt-get update && apt-get install -y cmake

ARG LIBHERMIT=libhermit.a


FROM build_base AS lighttpd_builder
ARG LIBHERMIT
COPY lighttpd1.4 /src/lighttpd1.4
COPY options.cmake hermit.cmake /src/
COPY ${LIBHERMIT} /hermit/libhermit.a
RUN cmake -C /src/options.cmake --toolchain /src/hermit.cmake -S /src/lighttpd1.4 -B /build \
	&& cmake --build /build --target lighttpd -j"$(nproc)"
COPY lighttpd.conf test100.html test10k.html /src/
RUN install -Dm755 -s --strip-program=x86_64-hermit-strip /build/build/lighttpd /lighttpd-root/bin/lighttpd \
	&& install -Dm644 /src/lighttpd.conf /lighttpd-root/lighttpd.conf \
	&& install -Dm644 /src/test100.html /lighttpd-root/lighttpd1.4/test100.html \
	&& install -Dm644 /src/test10k.html /lighttpd-root/lighttpd1.4/test10k.html


FROM build_base AS lighttpd_hermit
COPY --from=lighttpd_builder /lighttpd-root /lighttpd-root

FROM ubuntu:24.04 AS ubuntu_base
RUN apt update && apt install -y gcc g++ make cmake


FROM ubuntu_base AS lighttpd_builder
COPY . /src
RUN cmake -C /src/linux.cmake -S /src/lighttpd1.4 -B /build \
	&& cmake --build /build --target lighttpd -j"$(nproc)"
RUN install -Dm755 /build/build/lighttpd /lighttpd-root/bin/lighttpd \
	&& install -Dm644 /src/lighttpd.conf /lighttpd-root/lighttpd.conf \
	&& install -Dm644 /src/test100.html /lighttpd-root/lighttpd1.4/test100.html \
	&& install -Dm644 /src/test10k.html /lighttpd-root/lighttpd1.4/test10k.html


FROM ubuntu_base AS lighttpd_linux
COPY --from=lighttpd_builder /lighttpd-root /lighttpd-root
CMD ["/lighttpd-root/bin/lighttpd", "-D", "-f", "/lighttpd-root/lighttpd.conf"]

FROM ubuntu:24.04 AS build

ENV HOME=/workspace
RUN mkdir /output && mkdir -p /workspace/build

RUN apt-get update -y && apt-get -y install cmake \
    build-essential autoconf bison gawk nasm \
    ninja-build pkg-config python3 python3-click \
    python3-jinja2 python3-pip python3-pyelftools wget \
    meson python3-tomli python3-tomli-w \
    libprotobuf-c-dev protobuf-c-compiler protobuf-compiler \
    python3-cryptography python3-pip python3-protobuf \
    virtiofsd socat curl rustup git

ADD https://github.com/gramineproject/gramine-tdx.git#b6e97234ec8afce4a5fb6ce94aeea6869a3bb82e /workspace/gramine-tdx
ADD --keep-git-dir=true https://github.com/confidential-containers/td-shim.git#0362d0bc6d784170af28551e0b9bc6fd5ad414d2 /workspace/td-shim

RUN rustup set auto-self-update disable
RUN rustup toolchain install 1.88.0 --target x86_64-unknown-none
RUN rustup default 1.88.0
RUN cd /workspace/td-shim && git submodule update --init --recursive && ./sh_script/preparation.sh && cargo image --release

RUN meson setup /workspace/build /workspace/gramine-tdx --buildtype release -Dskeleton=enabled -Ddirect=enabled -Dsgx=enabled -Dvm=enabled -Dtdx=enabled --prefix /output

RUN ninja -C /workspace/build
RUN HOME=/workspace ninja -C /workspace/build install

FROM scratch
COPY --from=build /output/ /
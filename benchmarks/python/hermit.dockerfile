FROM registry.git.rwth-aachen.de/acs/public/hermit-os/packages:latest AS build_base
RUN pacman -Syu --noconfirm hermit-openblas pkgconf make
RUN pacman -U  --noconfirm https://archive.archlinux.org/packages/p/python/python-3.11.3-1-x86_64.pkg.tar.zst

ARG LIBHERMIT=libhermit-uhyve.a
ARG PYTHON_VARIANT=hermit

FROM build_base AS hermit_python_base
COPY python /python
ARG LIBHERMIT
COPY ${LIBHERMIT} /python/libhermit.a
RUN rm /usr/x86_64-hermit/lib/libhermit.a
WORKDIR /python
ARG PYTHON_VARIANT
RUN ./configure-variant.sh ${PYTHON_VARIANT}
RUN make -j && make install -j

FROM build_base AS hermit_numpy_builder
COPY --from=hermit_python_base /python-root /opt/hermit-python
COPY numpy /hermit-numpy
WORKDIR /hermit-numpy
RUN make -j && make install

FROM hermit_python_base AS hermit_python_numpy
COPY --from=hermit_numpy_builder /hermit-numpy/Modules_Setup_ext .
RUN make clean
COPY --from=hermit_numpy_builder /hermit-numpy/build-hermit/lib/* /python
ARG LIBHERMIT
COPY ${LIBHERMIT} /python/libhermit.a
ARG PYTHON_VARIANT
RUN ./configure-variant.sh ${PYTHON_VARIANT} \
    && cat Modules_Setup_ext >> /python/Modules/Setup \
    && make -j && make install -j \
    && x86_64-hermit-strip /python-root/bin/python3.11
COPY --from=hermit_numpy_builder /hermit-numpy/build-hermit/installed/numpy /python-root/lib/python3.11/site-packages/numpy

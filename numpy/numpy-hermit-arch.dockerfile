FROM registry.git.rwth-aachen.de/acs/public/hermit-os/packages:latest AS build_base
RUN pacman -Syu --noconfirm hermit-openblas pkgconf make
RUN pacman -U  --noconfirm https://archive.archlinux.org/packages/p/python/python-3.11.3-1-x86_64.pkg.tar.zst


# ================================
# Hermit Python
# ================================

FROM build_base AS hermit_python_base
COPY python /python
COPY libhermit.a /python
RUN rm /usr/x86_64-hermit/lib/libhermit.a
WORKDIR /python
RUN ./configure-variant.sh hermit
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
COPY ./libhermit.a /python
RUN ./configure-variant.sh hermit \
    && cat Modules_Setup_ext >> /python/Modules/Setup \
    && make -j && make install -j
COPY --from=hermit_numpy_builder /hermit-numpy/build-hermit/installed/numpy /python-root/lib/python3.11/site-packages/numpy

# ================================
# Hermit Snapshot Python
# ================================

FROM build_base AS hermit_snapshot_python_base
COPY python /python
COPY libhermit.a /python
RUN rm /usr/x86_64-hermit/lib/libhermit.a
WORKDIR /python
RUN ./configure-variant.sh hermit-snapshot
RUN make -j && make install -j

FROM build_base AS hermit_snapshot_numpy_builder
COPY --from=hermit_snapshot_python_base /python-root /opt/hermit-python
COPY numpy /hermit-numpy
WORKDIR /hermit-numpy
RUN make -j && make install

FROM hermit_snapshot_python_base AS hermit_snapshot_python_numpy
COPY --from=hermit_snapshot_numpy_builder /hermit-numpy/Modules_Setup_ext .
RUN make clean
COPY --from=hermit_snapshot_numpy_builder /hermit-numpy/build-hermit/lib/* /python
COPY ./libhermit.a /python
RUN ./configure-variant.sh hermit-snapshot \
    && cat Modules_Setup_ext >> /python/Modules/Setup \
    && make -j && make install -j
COPY --from=hermit_snapshot_numpy_builder /hermit-numpy/build-hermit/installed/numpy /python-root/lib/python3.11/site-packages/numpy
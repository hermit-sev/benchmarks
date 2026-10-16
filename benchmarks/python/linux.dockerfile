# FROM ubuntu:22.04 AS openblas_base
# COPY numpy/OpenBLAS /OpenBLAS
# WORKDIR /OpenBLAS
# RUN LDFLAGS="-pie -L /OpenBLAS" CFLAGS="-pie -fPIE"  make -j VERBOSE=true
# RUN make PREFIX=/opt/hermit/x86_64-hermit install


FROM ubuntu:22.04 AS ubuntu_base
RUN apt update && apt install -y python3.11 python3.11-dev gcc g++ make


FROM ubuntu_base AS python_base
COPY python /python
WORKDIR /python
RUN ./configure-variant.sh linux
RUN make -j && make install -j


FROM ubuntu_base AS numpy_builder
COPY --from=python_base /python-root /opt/python
COPY numpy /linux-numpy
WORKDIR /linux-numpy
RUN make -j CC=gcc CXX=g++ AR=ar RANLIB=ranlib STRIP=strip PYTHON_INCLUDE=/usr/include/python3.11 BUILD_DIR=build-linux   && make install BUILD_DIR=build-linux


FROM python_base AS python_numpy
COPY --from=numpy_builder /linux-numpy/Modules_Setup_ext .
RUN make clean
COPY --from=numpy_builder /linux-numpy/build-linux/lib/* /python
RUN cat Modules_Setup_ext >> /python/Modules/Setup && make -j && make install -j
COPY --from=numpy_builder /linux-numpy/build-linux/installed/numpy /python-root/lib/python3.11/site-packages/numpy
# libpython/numpy are linked statically; the interpreter still uses glibc dynamically.
# Point at the standard RHEL/Alma loader path so guests do not need bundled dynlibs.
RUN apt-get update && apt-get install -y patchelf \
	&& strip /python-root/bin/python3.11 \
	&& patchelf --set-interpreter /lib64/ld-linux-x86-64.so.2 /python-root/bin/python3.11

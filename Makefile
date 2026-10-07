# Hypervisor benchmarking Makefile
# Guest images and hypervisor binaries are produced from external repositories.

UHYVE_REPO ?= ./uhyve
UHYVE_BIN := ./uhyve/target/release/uhyve
HERMIT_REPO ?= ./hermit-rs

FIRECRACKER_BIN := ./firecracker/firecracker
SNP_FW_BIN := ./firecracker/snp-fw.bin
SNP_DIRECT_BOOT_FW_BIN := ./firecracker/snp-fw-directboot.bin
FIRECRACKER_KERNEL_HASHER := ./firecracker/kernel-hasher
FIRECRACKER_ALL := ./firecracker/.stamp

HELLO_ITERATIONS ?= 25
PYTHON_ITERATIONS ?= 25
NETWORK_ITERATIONS ?= 25
NW_BOOT_ITERATIONS ?= 25
LIGHTTPD_ITERATIONS ?= 1
LIGHTTPD_CONCURRENCIES ?= 1,2,4,8
SCALING_ITERATIONS ?= 25
VALKEY_ITERATIONS ?= 1
VALKEY_CONCURRENCIES ?= 1,10,50,100
SCALING_CONCURRENCIES ?= 1,10,100,1000
HELLO_MEMORY_SIZES ?= 128,256,512,1024,2048,4096
NW_BOOT_MEMORY_SIZES ?= 128,256,512,1024,2048,4096
OVERHEAD_ITERATIONS ?= 25
OVERHEAD_CONCURRENCIES ?= 1,10,100
OUT_DIR ?= results
CONTAINER_RUNTIME ?= podman

# Benchmark timeouts in seconds
BENCH_TIMEOUT_HELLO ?= 1200
BENCH_TIMEOUT_NETWORK ?= 300
BENCH_TIMEOUT_NW_BOOT ?= 1200
BENCH_TIMEOUT_LIGHTTPD ?= 150
BENCH_TIMEOUT_VALKEY ?= 600
BENCH_TIMEOUT_PYTHON ?= 600
BENCH_TIMEOUT_SCALING ?= 1200
BENCH_TIMEOUT_MEMORY_OVERHEAD ?= 900

# Set SUDO=1 (or any non-empty value) to prefix privileged commands with sudo.
SUDO_PREFIX := $(if $(SUDO),sudo,)
export SUDO

RUST_STD_HERMIT_VERSION ?= 1.92.0
RUST_STD_HERMIT_URL := https://github.com/hermit-os/rust-std-hermit/releases/download/$(RUST_STD_HERMIT_VERSION)/rust-std-$(RUST_STD_HERMIT_VERSION)-x86_64-unknown-hermit.tar.gz
RUST_STD_HERMIT_STAMP := .rust-std-hermit-$(RUST_STD_HERMIT_VERSION).installed

# Kernel is built with 3/4 of the cores to avoid system lockup.
KERNEL_JOBS ?= $(shell n=$$(nproc 2>/dev/null || echo 4); echo $$((n>1?((n*3)/4):1)))
KERNEL_BUILD_ATTEMPTS ?= 2
IMAGES_BUILD := images/build

KERNEL_SRC := images/linux-kernel/linux-7.0.9
KERNEL_BUILD := $(abspath $(IMAGES_BUILD)/linux-kernel/build)
KERNEL_BUILD_PVH := $(abspath $(IMAGES_BUILD)/linux-kernel/build-pvh)
KERNEL_BUILD_SEV := $(abspath $(IMAGES_BUILD)/linux-kernel/build-sev)
KERNEL_CONFIG_MICROVM := images/linux-kernel-config/microvm.config
KERNEL_CONFIG_PVH := images/linux-kernel-config/pvh.config
KERNEL_CONFIG_SEV := images/linux-kernel-config/sev.config

GRAMINE_BIN := ./gramine-tdx/bin/gramine-tdx

UBUNTU_BASE_IMAGE := $(IMAGES_BUILD)/noble-server-cloudimg-amd64.img
UBUNTU_VMLINUZ := $(IMAGES_BUILD)/linux-ubuntu/vmlinuz
UBUNTU_VMLINUX := $(IMAGES_BUILD)/linux-ubuntu/vmlinux
UBUNTU_INITRAMFS := $(IMAGES_BUILD)/linux-ubuntu/initramfs.img

IMAGES_TARGET := images/target

.DELETE_ON_ERROR:

# Keep running independent benchmarks when one fails or its images fail to build.
MAKEFLAGS += --keep-going

.PHONY: all bench-all check-deps ensure-tap-devices ensure-rust-musl ensure-rust-std-hermit \
	$(UHYVE_BIN)

all: bench-all

check-deps:
	@command -v cargo >/dev/null || (echo "cargo missing" && exit 1)
	@command -v timeout >/dev/null || (echo "timeout(1) missing (coreutils)" && exit 1)
	@command -v qemu-system-x86_64 >/dev/null || echo "warning: qemu-system-x86_64 not in PATH"

ensure-tap-devices:
	test -e /sys/class/net/tap10 || (echo "Tap devices not found. Creating (scripts/create_tap.sh) ..." && $(SUDO_PREFIX) scripts/create_tap.sh)

ensure-rust-musl:
	rustup target add x86_64-unknown-linux-musl --toolchain 1.92.0

ensure-rust-std-hermit: $(RUST_STD_HERMIT_STAMP)

$(RUST_STD_HERMIT_STAMP):
	@tmpdir=$$(mktemp -d) && trap 'rm -rf "$$tmpdir"' EXIT && \
	  wget "$(RUST_STD_HERMIT_URL)" -O "$$tmpdir/rust-std-hermit.tar.gz" && \
	  tar -xzf "$$tmpdir/rust-std-hermit.tar.gz" -C "$$tmpdir" && \
	  cd "$$tmpdir"/*/ && ./install.sh
	@touch "$@"

images/linux-kernel/linux-7.0.9:
	@mkdir -p images/linux-kernel
	wget "https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.0.9.tar.xz" -O images/linux-kernel/linux-7.0.9.tar.xz
	tar -C images/linux-kernel -xf images/linux-kernel/linux-7.0.9.tar.xz

# kernel_build_with_retry — run `make -j$(KERNEL_JOBS)` for a kernel tree, retrying
# transient parallel-build failures.
#
# Arguments:
#   $(1)  Out-of-tree build directory (kernel `O=` path)
define KERNEL_BUILD_WITH_RETRY
	@attempt=1; \
	while [ $$attempt -le $(KERNEL_BUILD_ATTEMPTS) ]; do \
	  echo "=== Linux kernel build attempt $$attempt/$(KERNEL_BUILD_ATTEMPTS) ==="; \
	  if $(MAKE) -C $(KERNEL_SRC) O=$1 -j$(KERNEL_JOBS); then \
	    break; \
	  fi; \
	  if [ $$attempt -eq $(KERNEL_BUILD_ATTEMPTS) ]; then \
	    echo "Kernel build failed after $(KERNEL_BUILD_ATTEMPTS) attempts."; \
	    exit 1; \
	  fi; \
	  echo "Retrying..."; \
	  sleep 1; \
	  attempt=$$((attempt + 1)); \
	done
endef

$(IMAGES_BUILD)/linux-kernel/vmlinuz $(IMAGES_BUILD)/linux-kernel/vmlinux &: $(KERNEL_SRC) $(KERNEL_CONFIG_MICROVM)
	@mkdir -p $(KERNEL_BUILD)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD) kvm_guest.config
	cd $(KERNEL_BUILD) && $(abspath $(KERNEL_SRC))/scripts/kconfig/merge_config.sh -m .config $(abspath $(KERNEL_CONFIG_MICROVM))
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD) olddefconfig
	$(call KERNEL_BUILD_WITH_RETRY,$(KERNEL_BUILD))
	@mkdir -p $(IMAGES_BUILD)/linux-kernel
	cp $(KERNEL_BUILD)/arch/x86/boot/bzImage $(IMAGES_BUILD)/linux-kernel/vmlinuz
	cp $(KERNEL_BUILD)/vmlinux $(IMAGES_BUILD)/linux-kernel/vmlinux

$(IMAGES_BUILD)/linux-kernel/vmlinuz-sev $(IMAGES_BUILD)/linux-kernel/vmlinux-sev &: $(KERNEL_SRC) $(KERNEL_CONFIG_MICROVM) $(KERNEL_CONFIG_SEV)
	@mkdir -p $(KERNEL_BUILD_SEV)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_SEV) kvm_guest.config
	cd $(KERNEL_BUILD_SEV) && $(abspath $(KERNEL_SRC))/scripts/kconfig/merge_config.sh -m .config $(abspath $(KERNEL_CONFIG_MICROVM)) $(abspath $(KERNEL_CONFIG_SEV))
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_SEV) olddefconfig
	$(call KERNEL_BUILD_WITH_RETRY,$(KERNEL_BUILD_SEV))
	@mkdir -p $(IMAGES_BUILD)/linux-kernel
	cp $(KERNEL_BUILD_SEV)/arch/x86/boot/bzImage $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev
	cp $(KERNEL_BUILD_SEV)/vmlinux $(IMAGES_BUILD)/linux-kernel/vmlinux-sev

$(IMAGES_BUILD)/linux-kernel/vmlinux-pvh: $(KERNEL_SRC) $(KERNEL_CONFIG_PVH)
	@mkdir -p $(KERNEL_BUILD_PVH)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) kvm_guest.config
	cd $(KERNEL_BUILD_PVH) && $(abspath $(KERNEL_SRC))/scripts/kconfig/merge_config.sh -m .config $(abspath $(KERNEL_CONFIG_PVH))
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) olddefconfig
	$(call KERNEL_BUILD_WITH_RETRY,$(KERNEL_BUILD_PVH))
	@mkdir -p $(IMAGES_BUILD)/linux-kernel
	cp $(KERNEL_BUILD_PVH)/vmlinux $(IMAGES_BUILD)/linux-kernel/vmlinux-pvh


$(IMAGES_BUILD)/linux-kernel/vmlinux-sev.hash: $(IMAGES_BUILD)/linux-kernel/vmlinux-sev $(FIRECRACKER_KERNEL_HASHER)
	$(FIRECRACKER_KERNEL_HASHER) $(IMAGES_BUILD)/linux-kernel/vmlinux-sev > $(IMAGES_BUILD)/linux-kernel/vmlinux-sev.hash

$(IMAGES_BUILD)/linux-kernel/vmlinuz-sev.hash: $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev $(FIRECRACKER_KERNEL_HASHER)
	$(FIRECRACKER_KERNEL_HASHER) $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev > $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev.hash


HERMIT_BUILD := $(IMAGES_BUILD)/hermit-kernel
LIBHERMIT_UHYVE := $(HERMIT_BUILD)/libhermit-uhyve.a
LIBHERMIT_SEV_UHYVE := $(HERMIT_BUILD)/libhermit-sev-uhyve.a

# Kernel default features without dhcpv4, so the guest uses the static `-ip`.
LIBHERMIT_UHYVE_FEATURES := uhyve,newlib,mman,acpi,fsgsbase,kernel-stack,pci-ids,pci,smp,tcp,virtio-fs,virtio-net,virtio-vsock

HERMIT_KERNEL_SRCS := $(shell find hermit-rs/kernel/src -name '*.rs')

$(LIBHERMIT_UHYVE): $(HERMIT_KERNEL_SRCS)
	@mkdir -p $(dir $@)
	cd hermit-rs/kernel && \
	    cargo xtask build --arch x86_64 --no-default-features --features $(LIBHERMIT_UHYVE_FEATURES) --release
	cp hermit-rs/kernel/target/x86_64/release/libhermit.a $@

$(LIBHERMIT_SEV_UHYVE): $(HERMIT_KERNEL_SRCS)
	@mkdir -p $(dir $@)
	cd hermit-rs/kernel && \
	    cargo xtask build --arch x86_64 --no-default-features --features $(LIBHERMIT_UHYVE_FEATURES),amd-sev --release
	cp hermit-rs/kernel/target/x86_64/release/libhermit.a $@


numpy/x86_64-hermit-loader-x86_64: images/hermit-loader-x86_64
	ln -s $(abspath $<) $@

PYTHON_BUILD := $(IMAGES_BUILD)/python

# $(1)=root suffix  $(2)=libhermit slug (uhyve|sev-uhyve)  $(3)=build.sh extra flags
define PYTHON_HERMIT_ROOT
$(PYTHON_BUILD)/root-$(1)/.tree.stamp: $(HERMIT_BUILD)/libhermit-$(2).a numpy/x86_64-hermit-loader-x86_64
	@mkdir -p $(PYTHON_BUILD)/root-$(1)
	cp $(HERMIT_BUILD)/libhermit-$(2).a numpy/libhermit-$(2).a
	cd numpy && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --hermit --libhermit libhermit-$(2).a $(3) \
	  --outdir ../$(PYTHON_BUILD)/root-$(1)
	@touch $$@

$(PYTHON_BUILD)/root-$(1)/.stamp: numpy/bench.py $(PYTHON_BUILD)/root-$(1)/.tree.stamp
	cp numpy/bench.py $(PYTHON_BUILD)/root-$(1)/
	@touch $$@
endef

$(eval $(call PYTHON_HERMIT_ROOT,hermit,uhyve,))
$(eval $(call PYTHON_HERMIT_ROOT,hermit-snapshot,uhyve,--snapshot))
$(eval $(call PYTHON_HERMIT_ROOT,hermit-sev,sev-uhyve,))

# Symlinks so BENCHMARK(python,…) Hermit targets use the numpy-built ELF/tree.
$(IMAGES_BUILD)/python-hermit-uhyve: $(PYTHON_BUILD)/root-hermit/.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(PYTHON_BUILD)/root-hermit)/bin/python3.11 $@

$(IMAGES_BUILD)/python-hermit-uhyve-sev: $(PYTHON_BUILD)/root-hermit-sev/.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(PYTHON_BUILD)/root-hermit-sev)/bin/python3.11 $@

$(IMAGES_BUILD)/python-hermit-snapshot: $(PYTHON_BUILD)/root-hermit-snapshot/.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(PYTHON_BUILD)/root-hermit-snapshot)/bin/python3.11 $@

$(PYTHON_BUILD)/root-linux/.tree.stamp: numpy/build.sh numpy/numpy-linux.dockerfile
	@mkdir -p $(PYTHON_BUILD)/root-linux
	cd numpy && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --linux --outdir ../$(PYTHON_BUILD)/root-linux
	@sync $(PYTHON_BUILD)/root-linux 2>/dev/null || sync
	@touch $@

$(PYTHON_BUILD)/root-linux/.stamp: numpy/bench.py $(PYTHON_BUILD)/root-linux/.tree.stamp
	cp numpy/bench.py $(PYTHON_BUILD)/root-linux/
	@touch $@

$(PYTHON_BUILD)/root-linux: $(PYTHON_BUILD)/root-linux/.stamp
	@:

.PHONY: images-python images-python-hermit images-python-linux
images-python-hermit: \
	$(IMAGES_BUILD)/python-hermit-uhyve \
	$(IMAGES_BUILD)/python-hermit-uhyve-sev
#	$(IMAGES_BUILD)/python-hermit-snapshot
images-python-linux: \
	$(IMAGES_BUILD)/python-linux-ubuntu.qcow2 \
	$(IMAGES_BUILD)/python-linux-ubuntu-firecracker.qcow2 \
	$(IMAGES_BUILD)/python-linux-minimal-initrd.img \
	$(IMAGES_BUILD)/python-linux-minimal-initrd-qemu-microvm.img
images-python: images-python-hermit images-python-linux

# --- valkey ---

VALKEY_BUILD := $(IMAGES_BUILD)/valkey

# $(1)=root suffix  $(2)=libhermit slug (uhyve|sev-uhyve)
define VALKEY_HERMIT_ROOT
$(VALKEY_BUILD)/root-$(1)/.tree.stamp: $(HERMIT_BUILD)/libhermit-$(2).a valkey/build.sh valkey/valkey-hermit.dockerfile
	cp $(HERMIT_BUILD)/libhermit-$(2).a valkey/libhermit-$(2).a
	cd valkey && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --hermit --libhermit libhermit-$(2).a \
	  --outdir ../$(VALKEY_BUILD)/root-$(1)
	@touch $$@
endef

$(eval $(call VALKEY_HERMIT_ROOT,hermit,uhyve))
$(eval $(call VALKEY_HERMIT_ROOT,hermit-sev,sev-uhyve))

# Symlinks so BENCHMARK(valkey,…) Hermit targets use the built ELF.
$(IMAGES_BUILD)/valkey-hermit-uhyve: $(VALKEY_BUILD)/root-hermit/.tree.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(VALKEY_BUILD)/root-hermit)/bin/valkey-server $@

$(IMAGES_BUILD)/valkey-hermit-uhyve-sev: $(VALKEY_BUILD)/root-hermit-sev/.tree.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(VALKEY_BUILD)/root-hermit-sev)/bin/valkey-server $@

$(VALKEY_BUILD)/root-linux/.tree.stamp: valkey/build.sh valkey/valkey-linux.dockerfile
	cd valkey && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --linux --outdir ../$(VALKEY_BUILD)/root-linux
	@touch $@

# Host-side load generator.
$(VALKEY_BUILD)/root-benchmark/.tree.stamp: valkey/build.sh valkey/valkey-benchmark.dockerfile
	cd valkey && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --benchmark --outdir ../$(VALKEY_BUILD)/root-benchmark
	@touch $@

$(VALKEY_BUILD)/valkey-benchmark: $(VALKEY_BUILD)/root-benchmark/.tree.stamp
	ln -sfn $(abspath $(VALKEY_BUILD)/root-benchmark)/bin/valkey-benchmark $@

.PHONY: images-valkey images-valkey-hermit images-valkey-linux
images-valkey-hermit: \
	$(IMAGES_BUILD)/valkey-hermit-uhyve \
	$(IMAGES_BUILD)/valkey-hermit-uhyve-sev
images-valkey-linux: \
	$(IMAGES_BUILD)/valkey-linux-ubuntu.qcow2 \
	$(IMAGES_BUILD)/valkey-linux-ubuntu-firecracker.qcow2 \
	$(IMAGES_BUILD)/valkey-linux-minimal-initrd.img \
	$(IMAGES_BUILD)/valkey-linux-minimal-initrd-qemu-microvm.img
images-valkey: images-valkey-hermit images-valkey-linux $(VALKEY_BUILD)/valkey-benchmark

# --- lighttpd ---

LIGHTTPD_BUILD := $(IMAGES_BUILD)/lighttpd
LIGHTTPD_SRC := lighttpd/build.sh lighttpd/lighttpd.conf lighttpd/options.cmake \
	lighttpd/test100.html lighttpd/test10k.html

# $(1)=root suffix  $(2)=libhermit slug (uhyve|sev-uhyve)
define LIGHTTPD_HERMIT_ROOT
$(LIGHTTPD_BUILD)/root-$(1)/.tree.stamp: $(HERMIT_BUILD)/libhermit-$(2).a $(LIGHTTPD_SRC) lighttpd/hermit.cmake lighttpd/lighttpd-hermit.dockerfile
	cp $(HERMIT_BUILD)/libhermit-$(2).a lighttpd/libhermit-$(2).a
	cd lighttpd && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --hermit --libhermit libhermit-$(2).a \
	  --outdir ../$(LIGHTTPD_BUILD)/root-$(1)
	@touch $$@
endef

$(eval $(call LIGHTTPD_HERMIT_ROOT,hermit,uhyve))
$(eval $(call LIGHTTPD_HERMIT_ROOT,hermit-sev,sev-uhyve))

# Symlinks so BENCHMARK(lighttpd,…) Hermit targets use the built ELF/tree.
$(IMAGES_BUILD)/lighttpd-hermit-uhyve: $(LIGHTTPD_BUILD)/root-hermit/.tree.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(LIGHTTPD_BUILD)/root-hermit)/bin/lighttpd $@

$(IMAGES_BUILD)/lighttpd-hermit-uhyve-sev: $(LIGHTTPD_BUILD)/root-hermit-sev/.tree.stamp
	@mkdir -p $(dir $@)
	ln -sfn $(abspath $(LIGHTTPD_BUILD)/root-hermit-sev)/bin/lighttpd $@

$(LIGHTTPD_BUILD)/root-linux/.tree.stamp: $(LIGHTTPD_SRC) lighttpd/linux.cmake lighttpd/lighttpd-linux.dockerfile
	cd lighttpd && CONTAINER_RUNTIME="$(SUDO_PREFIX) $(CONTAINER_RUNTIME)" ./build.sh --linux --outdir ../$(LIGHTTPD_BUILD)/root-linux
	@touch $@

.PHONY: images-lighttpd images-lighttpd-hermit images-lighttpd-linux
images-lighttpd-hermit: \
	$(IMAGES_BUILD)/lighttpd-hermit-uhyve \
	$(IMAGES_BUILD)/lighttpd-hermit-uhyve-sev
images-lighttpd-linux: \
	$(IMAGES_BUILD)/lighttpd-linux-ubuntu.qcow2 \
	$(IMAGES_BUILD)/lighttpd-linux-ubuntu-firecracker.qcow2 \
	$(IMAGES_BUILD)/lighttpd-linux-minimal-initrd.img \
	$(IMAGES_BUILD)/lighttpd-linux-minimal-initrd-qemu-microvm.img
images-lighttpd: images-lighttpd-hermit images-lighttpd-linux

# --- hypervisors ---

$(UHYVE_BIN):
	cargo build --release --manifest-path $(UHYVE_REPO)/Cargo.toml

uhyve: $(UHYVE_BIN)

$(GRAMINE_BIN):
	mkdir -p ./gramine-tdx
	docker build gramine-tdx/ --output ./gramine-tdx/ --build-arg output="$(abspath ./gramine-tdx)"
	sed -i -e 's#/output/lib/x86_64-linux-gnu/gramine/tdx/#./gramine-tdx/td-shim/#' ./gramine-tdx/bin/gramine-tdx

$(FIRECRACKER_BIN):
	@mkdir -p firecracker
	wget https://github.com/hermit-sev/firecracker/releases/download/v1.17.0-sev.3/firecracker -O $@
	chmod +x $@

$(SNP_FW_BIN):
	@mkdir -p firecracker
	wget https://github.com/hermit-sev/rust-hypervisor-firmware/releases/download/2026.09.28-1/snp-fw.bin -O $@

$(FIRECRACKER_KERNEL_HASHER):
	@mkdir -p firecracker
	wget https://github.com/hermit-sev/severifast-kernel-hasher/releases/download/2026.09.28/kernel-hasher -O $@
	chmod +x $@

$(SNP_DIRECT_BOOT_FW_BIN):
	@mkdir -p firecracker
	wget https://github.com/hermit-sev/rust-hypervisor-firmware/releases/download/2026.09.28-1/snp-fw-directboot.bin -O $@

$(FIRECRACKER_ALL): $(FIRECRACKER_BIN) $(SNP_FW_BIN) $(SNP_DIRECT_BOOT_FW_BIN) $(FIRECRACKER_KERNEL_HASHER)
	touch $@

$(UBUNTU_BASE_IMAGE):
	wget https://cloud-images.ubuntu.com/noble/20260926/noble-server-cloudimg-amd64.img -O $@

$(UBUNTU_VMLINUZ) $(UBUNTU_INITRAMFS) &:
	@mkdir -p $(IMAGES_BUILD)/linux-ubuntu
	wget https://cloud-images.ubuntu.com/noble/20260926/unpacked/noble-server-cloudimg-amd64-initrd-generic -O $(UBUNTU_INITRAMFS)
	wget https://cloud-images.ubuntu.com/noble/20260926/unpacked/noble-server-cloudimg-amd64-vmlinuz-generic -O $(UBUNTU_VMLINUZ)

$(UBUNTU_VMLINUX): $(UBUNTU_VMLINUZ) scripts/extract-vmlinux
	scripts/extract-vmlinux $< > $@

$(UBUNTU_VMLINUX).hash: $(UBUNTU_VMLINUX) $(FIRECRACKER_KERNEL_HASHER)
	$(FIRECRACKER_KERNEL_HASHER) $(UBUNTU_VMLINUX) > $(UBUNTU_VMLINUX).hash

$(UBUNTU_VMLINUZ).hash: $(UBUNTU_VMLINUZ) $(FIRECRACKER_KERNEL_HASHER)
	$(FIRECRACKER_KERNEL_HASHER) $(UBUNTU_VMLINUZ) > $(UBUNTU_VMLINUZ).hash


images/hermit-loader-x86_64:
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64 -O $@

images/hermit-loader-x86_64-fc:
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64-fc -O $@


# -------------------------- images --------------------------

# Usage: $(call COPY_IF_CHANGED,DEST,SRC,BUILD_DEP)
#   DEST      — staged output path under (e.g. images/build/hello-uhyve-hermit)
#   SRC       — source binary to copy from (e.g. images/target/.../release/hello)
#   BUILD_DEP — prerequisite target that produces SRC (e.g. build-hello-hermit-uhyve)
#
# Writes a <DEST>.sha256 sidecar and only overwrites DEST when the source checksum
# differs, so downstream targets (qcow2, initrd, benchmarks) are not invalidated
# by unrelated rebuilds of the shared cargo output path.
define COPY_IF_CHANGED
$(1): $(3)
	@src="$(2)"; dst="$(1)"; chk="$(1).sha256"; \
	  newsum=$$$$(sha256sum "$$$$src" | awk '{print $$$$1}'); \
	  oldsum=; [ -f "$$$$chk" ] && read oldsum < "$$$$chk"; \
	  if [ -f "$$$$dst" ] && [ -n "$$$$oldsum" ] && [ "$$$$oldsum" = "$$$$newsum" ]; then \
	    echo "=== $$$$dst is up to date ==="; \
	  else \
	    echo "=== Staging $$$$dst ==="; \
	    mkdir -p "$$$$(dirname "$$$$dst")"; \
	    cp -f "$$$$src" "$$$$dst"; \
	  echo "$$$$newsum" > "$$$$chk"; \
	  fi
endef

# Usage: $(call RUN_IF_NEWER,prereq1 prereq2 ...,recipe)
#   Run recipe only when $$@ is missing or older than any prerequisite.
# Intended for use with cargo, as that is hard to integrate with make's timestamp based dependency tracking.
define RUN_IF_NEWER
@if [ -f $$@ ] && $(strip $(foreach p,$(1),[ ! $(p) -nt $$@ ] &&)) true; then \
	echo "=== $$@ is up to date ==="; \
else \
	echo "=== Building $$@ ==="; \
	$(2); \
fi
endef

# Usage: $(call APP_FOLDER_INIT_MUSL,slug,helpers-feature)
#   slug            — hypervisor variant (fc|qemu|ch)
#   helpers-feature — helpers crate feature (firecracker|qemu-microvm)
#
# Builds and stages the static musl PID-1 shim (images/minimal-linux-init-shim) per hypervisor.
define APP_FOLDER_INIT_MUSL
.PHONY: build-minimal-linux-init-shim-musl-$(1)
build-minimal-linux-init-shim-musl-$(1): ensure-rust-musl
	cd images/minimal-linux-init-shim && cargo build --release --features application-shutdown,minimal_linux,$(2) --target x86_64-unknown-linux-musl
$(eval $(call COPY_IF_CHANGED,$(IMAGES_BUILD)/minimal-linux-init-shim-musl-$(1),$(IMAGES_TARGET)/x86_64-unknown-linux-musl/release/minimal-linux-init-shim,build-minimal-linux-init-shim-musl-$(1)))
endef

# Usage: $(call APP_FOLDER_LINUX_UBUNTU_QCOW,ID,APP_FOLDER_BUILD,APP_FOLDER_DIR,APP_FOLDER_NAME,unit-suffix)
#   unit-suffix — '' for generic Ubuntu, -firecracker for Firecracker-specific systemd unit
define APP_FOLDER_LINUX_UBUNTU_QCOW
$(IMAGES_BUILD)/$(1)-linux-ubuntu$(5).qcow2: $(UBUNTU_BASE_IMAGE) images/$(1)/benchmark$(5).service $(2) $(3)/.tree.stamp scripts/virt-customize.sh
	$(call RUN_IF_NEWER,$(UBUNTU_BASE_IMAGE) images/$(1)/benchmark$(5).service $(2) $(3)/.tree.stamp scripts/virt-customize.sh,\
	  tmp="$$@.tmp.$$$$$$$$" && trap 'rm -f "$$$$tmp"' EXIT && \
	    cp $(UBUNTU_BASE_IMAGE) "$$$$tmp" && \
	    $(SUDO_PREFIX) scripts/virt-customize.sh "$$$$tmp" images/$(1)/benchmark$(5).service $(3) $(4) && \
	    mv -f "$$$$tmp" "$$@")
endef

# Usage: $(call APP_FOLDER_MINIMAL_INITRD,ID,APP_FOLDER_BUILD,APP_FOLDER_DIR,GUEST_MOUNT,shim-slug,initrd-suffix)
#   GUEST_MOUNT   — initramfs directory name (e.g. python-root → /python-root)
#   shim-slug     — fc|qemu|ch (matches minimal-linux-init-shim-musl-$(shim-slug))
#   initrd-suffix — '' for Firecracker, -qemu-microvm
define APP_FOLDER_MINIMAL_INITRD
$(IMAGES_BUILD)/$(1)-linux-minimal-initrd$(6).img: $(IMAGES_BUILD)/minimal-linux-init-shim-musl-$(5) $(2) $(3)/.tree.stamp scripts/build-app-folder-minimal-initrd.sh scripts/stage-app-folder-initrd.sh
	$(call RUN_IF_NEWER,$(IMAGES_BUILD)/minimal-linux-init-shim-musl-$(5) $(2) $(3)/.tree.stamp scripts/build-app-folder-minimal-initrd.sh scripts/stage-app-folder-initrd.sh,\
	  bash scripts/build-app-folder-minimal-initrd.sh $(IMAGES_BUILD)/minimal-linux-init-shim-musl-$(5) $(3) $$@ $(4))
endef

# Usage: $(call LINUX_APP_FOLDER_IMAGES,ID,APP_FOLDER_BUILD,APP_FOLDER_DIR,GUEST_MOUNT)
#   ID               — workload slug (e.g. python); prefixes linux-* guest images and images/<ID>/
#   APP_FOLDER_BUILD — make target that produces the application tree (prerequisite / staleness)
#   APP_FOLDER_DIR   — host directory copied to /$(GUEST_MOUNT) on Ubuntu and packed into minimal initramfs
#   GUEST_MOUNT      — guest directory name (e.g. python-root)
define LINUX_APP_FOLDER_IMAGES
$(eval $(call APP_FOLDER_LINUX_UBUNTU_QCOW,$(1),$(2),$(3),$(4),))
$(eval $(call APP_FOLDER_LINUX_UBUNTU_QCOW,$(1),$(2),$(3),$(4),-firecracker))
$(eval $(call APP_FOLDER_MINIMAL_INITRD,$(1),$(2),$(3),$(4),fc,))
$(eval $(call APP_FOLDER_MINIMAL_INITRD,$(1),$(2),$(3),$(4),qemu,-qemu-microvm))

$(IMAGES_BUILD)/$(1)-linux-ubuntu-firecracker.raw: $(IMAGES_BUILD)/$(1)-linux-ubuntu-firecracker.qcow2
	@echo "=== Building $$@ ==="
	tmp="$$@.tmp.$$$$$$$$" && trap 'rm -f "$$$$tmp"' EXIT && \
	  qemu-img convert -O raw "$$<" "$$$$tmp" && \
	  mv -f "$$$$tmp" "$$@"
endef

# -------------------------- linux app-folder images --------------------------

$(eval $(call APP_FOLDER_INIT_MUSL,fc,firecracker))
$(eval $(call APP_FOLDER_INIT_MUSL,qemu,qemu-microvm))

# Python workload: numpy/build.sh --linux fills python/root-linux/; initrd mounts it as /python-root.
$(eval $(call LINUX_APP_FOLDER_IMAGES,python,$(PYTHON_BUILD)/root-linux/.stamp,$(PYTHON_BUILD)/root-linux,python-root))
$(eval $(call LINUX_APP_FOLDER_IMAGES,valkey,$(VALKEY_BUILD)/root-linux/.tree.stamp,$(VALKEY_BUILD)/root-linux,valkey-root))
$(eval $(call LINUX_APP_FOLDER_IMAGES,lighttpd,$(LIGHTTPD_BUILD)/root-linux/.tree.stamp,$(LIGHTTPD_BUILD)/root-linux,lighttpd-root))



# Usage: $(call IMAGES,ID)
#   ID         — workload slug (e.g. hello, network)
comma := ,

define IMAGES

# Per-workload staged binaries
$(eval HERMIT_$(1)_UHYVE := $(IMAGES_BUILD)/$(1)-hermit-uhyve)
$(eval HERMIT_$(1)_SNAPSHOT := $(IMAGES_BUILD)/$(1)-hermit-snapshot)
$(eval HERMIT_$(1)_UHYVE_SEV := $(IMAGES_BUILD)/$(1)-hermit-uhyve-sev)
$(eval HERMIT_$(1)_PVH := $(IMAGES_BUILD)/$(1)-hermit-pvh)
$(eval HERMIT_$(1)_PVH_CH := $(IMAGES_BUILD)/$(1)-hermit-pvh-ch)
$(eval HERMIT_$(1)_SEVERIFAST := $(IMAGES_BUILD)/$(1)-hermit-severifast)
$(eval LINUX_$(1)_ELF := $(IMAGES_BUILD)/$(1)-linux)
$(eval LINUX_$(1)_MUSL_FC := $(IMAGES_BUILD)/$(1)-linux-musl-fc)
$(eval LINUX_$(1)_MUSL_QEMU := $(IMAGES_BUILD)/$(1)-linux-musl-qemu)
$(eval LINUX_$(1)_MUSL_CH := $(IMAGES_BUILD)/$(1)-linux-musl-ch)


# --- rust build recipes ---

.PHONY: build-$(1)-hermit-uhyve build-$(1)-hermit-uhyve-sev build-$(1)-hermit-snapshot build-$(1)-hermit-pvh build-$(1)-hermit-pvh-ch \
	build-$(1)-linux build-$(1)-linux-musl-fc build-$(1)-linux-musl-qemu build-$(1)-linux-musl-ch

build-$(1)-hermit-uhyve: ensure-rust-std-hermit
	cd images/$(1) && cargo build --release --features uhyve --target x86_64-unknown-hermit

build-$(1)-hermit-uhyve-sev: ensure-rust-std-hermit
	cd images/$(1) && cargo build --release --features uhyve,hermit/amd-sev --target x86_64-unknown-hermit

build-$(1)-hermit-severifast: ensure-rust-std-hermit
	cd images/$(1) && cargo build --release --features hermit/linux-boot,hermit/amd-sev --target x86_64-unknown-hermit

build-$(1)-hermit-snapshot: ensure-rust-std-hermit
	cd images/$(1) && cargo build --release --features snapshot --target x86_64-unknown-hermit

# MMIO virtio (qemu-microvm); do not enable pci-network here.
build-$(1)-hermit-pvh: ensure-rust-std-hermit
	cd images/$(1) && cargo rustc --release --features hermit/pvh --target x86_64-unknown-hermit -- -Crelocation-model=static

build-$(1)-linux:
	cd images/$(1) && cargo build --release

build-$(1)-linux-musl-fc: ensure-rust-musl
	cd images/$(1) && cargo build --release --features application-shutdown,helpers/firecracker$(if $(filter network nw-boot,$(1)),$(comma)minimal_linux) --target x86_64-unknown-linux-musl

build-$(1)-linux-musl-qemu: ensure-rust-musl
	cd images/$(1) && cargo build --release --features application-shutdown,helpers/qemu-microvm$(if $(filter network nw-boot,$(1)),$(comma)minimal_linux) --target x86_64-unknown-linux-musl

$(call COPY_IF_CHANGED,$(HERMIT_$(1)_UHYVE),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-uhyve)
$(call COPY_IF_CHANGED,$(HERMIT_$(1)_SNAPSHOT),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-snapshot)
$(call COPY_IF_CHANGED,$(HERMIT_$(1)_UHYVE_SEV),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-uhyve-sev)
$(call COPY_IF_CHANGED,$(HERMIT_$(1)_PVH),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-pvh)
$(call COPY_IF_CHANGED,$(HERMIT_$(1)_PVH_CH),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-pvh-ch)
$(call COPY_IF_CHANGED,$(HERMIT_$(1)_SEVERIFAST),$(IMAGES_TARGET)/x86_64-unknown-hermit/release/$(1),build-$(1)-hermit-severifast)
$(call COPY_IF_CHANGED,$(LINUX_$(1)_ELF),$(IMAGES_TARGET)/release/$(1),build-$(1)-linux)
$(call COPY_IF_CHANGED,$(LINUX_$(1)_MUSL_FC),$(IMAGES_TARGET)/x86_64-unknown-linux-musl/release/$(1),build-$(1)-linux-musl-fc)
$(call COPY_IF_CHANGED,$(LINUX_$(1)_MUSL_QEMU),$(IMAGES_TARGET)/x86_64-unknown-linux-musl/release/$(1),build-$(1)-linux-musl-qemu)
$(call COPY_IF_CHANGED,$(LINUX_$(1)_MUSL_CH),$(IMAGES_TARGET)/x86_64-unknown-linux-musl/release/$(1),build-$(1)-linux-musl-ch)

$(HERMIT_$(1)_SEVERIFAST).hash: $(HERMIT_$(1)_SEVERIFAST) $(FIRECRACKER_KERNEL_HASHER)
	$(FIRECRACKER_KERNEL_HASHER) $(HERMIT_$(1)_SEVERIFAST) > $(HERMIT_$(1)_SEVERIFAST).hash

# --- qcow2 images ---

$(IMAGES_BUILD)/$(1)-linux-ubuntu.qcow2: $(UBUNTU_BASE_IMAGE) images/$(1)/benchmark.service $(LINUX_$(1)_ELF)
	$(call RUN_IF_NEWER,$(UBUNTU_BASE_IMAGE) images/$(1)/benchmark.service $(LINUX_$(1)_ELF),\
	  tmp="$$@.tmp.$$$$$$$$" && trap 'rm -f "$$$$tmp"' EXIT && \
	    cp $(UBUNTU_BASE_IMAGE) "$$$$tmp" && \
	    $(SUDO_PREFIX) scripts/virt-customize.sh "$$$$tmp" $(LINUX_$(1)_ELF) images/$(1)/benchmark.service && \
	    mv -f "$$$$tmp" "$$@")

$(IMAGES_BUILD)/$(1)-linux-ubuntu-firecracker.qcow2: $(UBUNTU_BASE_IMAGE) images/$(1)/benchmark-firecracker.service $(LINUX_$(1)_ELF)
	$(call RUN_IF_NEWER,$(UBUNTU_BASE_IMAGE) images/$(1)/benchmark-firecracker.service $(LINUX_$(1)_ELF),\
	  tmp="$$@.tmp.$$$$$$$$" && trap 'rm -f "$$$$tmp"' EXIT && \
	    cp $(UBUNTU_BASE_IMAGE) "$$$$tmp" && \
	    $(SUDO_PREFIX) scripts/virt-customize.sh "$$$$tmp" $(LINUX_$(1)_ELF) images/$(1)/benchmark-firecracker.service && \
	    mv -f "$$$$tmp" "$$@")

$(IMAGES_BUILD)/$(1)-linux-ubuntu-firecracker.raw: $(IMAGES_BUILD)/$(1)-linux-ubuntu-firecracker.qcow2
	@echo "=== Building $$@ ==="
	tmp="$$@.tmp.$$$$$$$$" && trap 'rm -f "$$$$tmp"' EXIT && \
	  qemu-img convert -O raw "$$<" "$$$$tmp" && \
	  mv -f "$$$$tmp" "$$@"

$(IMAGES_BUILD)/$(1)-linux-minimal-initrd.img: $(LINUX_$(1)_MUSL_FC)
	$(call RUN_IF_NEWER,$(LINUX_$(1)_MUSL_FC),\
	  stage=$$$$(mktemp -d) && \
	    cp $(LINUX_$(1)_MUSL_FC) $$$$stage/init && \
	    (cd $$$$stage && find . | cpio --quiet -H newc -o) | gzip -9 -n > $$@ && \
	    rm -rf $$$$stage)

$(IMAGES_BUILD)/$(1)-linux-minimal-initrd.img.hash: $(IMAGES_BUILD)/$(1)-linux-minimal-initrd.img
	sha256sum $(IMAGES_BUILD)/$(1)-linux-minimal-initrd.img | awk '{print $$$$1}' | xxd -r -p > $(IMAGES_BUILD)/$(1)-linux-minimal-initrd.img.hash

$(IMAGES_BUILD)/$(1)-linux-minimal-initrd-qemu-microvm.img: $(LINUX_$(1)_MUSL_QEMU)
	$(call RUN_IF_NEWER,$(LINUX_$(1)_MUSL_QEMU),\
	  stage=$$$$(mktemp -d) && \
	    cp $(LINUX_$(1)_MUSL_QEMU) $$$$stage/init && \
	    (cd $$$$stage && echo init | cpio --quiet -H newc -o) | gzip -9 -n > $$@ && \
	    rm -rf $$$$stage)
endef

$(eval $(call IMAGES,hello))
$(eval $(call IMAGES,network))
$(eval $(call IMAGES,scaling))
$(eval $(call IMAGES,nw-boot))
$(eval $(call IMAGES,memory-overhead))

# -------------------------- benchmarks --------------------------
#
# Usage: $(call BENCHMARK,ID,IMAGE,ITERATIONS,NETWORK,OTHER_ARGS,TIMEOUT_SECS,RUN_PREFIX,APP_FOLDER_BASE)
#   RUN_PREFIX — optional command prefix (e.g. systemd-run … --) for cgroup-scoped runs
#   ID         — benchmark slug and target prefix (e.g. network-send)
#   IMAGE      — guest image stem under images/ (e.g. network for network-send)
#   NETWORK    — non-empty adds ensure-tap-devices
#   OTHER_ARGS — optional extra args passed to cargo run (e.g. --concurrency 10)
#   TIMEOUT_SECS — wall-clock cap for one platform run (required)
#   APP_FOLDER_BASE — optional Hermit virtio-fs host tree; variants use $(8), $(8)-snapshot, $(8)-pvh, $(8)-sev

define BENCHMARK
bench-$(1)-uhyve-hermit: $(UHYVE_BIN) $(IMAGES_BUILD)/$(2)-hermit-uhyve $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-uhyve \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-file $(OUT_DIR)/$(1)__uhyve-hermit.json \
	  $(if $(8),--app-folder-host $(abspath $(8)),) \
	  $(5)

bench-$(1)-uhyve-sev-hermit: $(UHYVE_BIN) $(IMAGES_BUILD)/$(2)-hermit-uhyve-sev $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform uhyve-hermit \
	  --sev \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-uhyve-sev \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-file $(OUT_DIR)/$(1)__uhyve-sev-hermit.json \
	  $(if $(8),--app-folder-host $(abspath $(8)-sev),) \
	  $(5)

bench-$(1)-uhyve-snapshot-hermit: $(UHYVE_BIN) $(IMAGES_BUILD)/$(2)-hermit-snapshot $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform uhyve-snapshot-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-snapshot \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-file $(OUT_DIR)/$(1)__uhyve-snapshot-hermit.json \
	  $(if $(8),--app-folder-host $(abspath $(8)-snapshot),) \
	  $(5)

bench-$(1)-qemu-hermit: $(IMAGES_BUILD)/$(2)-hermit-uhyve images/hermit-loader-x86_64 $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform qemu-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-uhyve \
	  --loader images/hermit-loader-x86_64 \
	  --out-file $(OUT_DIR)/$(1)__qemu-hermit.json \
	  $(if $(8),--app-folder-host $(abspath $(8)),) \
	  $(5)

bench-$(1)-gramine-tdx: $(GRAMINE_BIN) $(LINUX_$(2)_ELF) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform gramine-tdx \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --gramine-executable $(LINUX_$(1)_ELF) \
	  --loader ./gramine-tdx \
	  --out-file $(OUT_DIR)/$(1)__gramine-tdx.json \
	  $(if $(8),--app-folder-host $(abspath $(8)),) \
	  $(5)

bench-$(1)-qemu-microvm-hermit: $(IMAGES_BUILD)/$(2)-hermit-pvh $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform qemu-microvm-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-pvh \
	  --out-file $(OUT_DIR)/$(1)__qemu-microvm-hermit.json \
	  $(if $(8),--app-folder-host $(abspath $(8)-pvh),) \
	  $(5)

bench-$(1)-firecracker-hermit: $(FIRECRACKER_BIN) $(if $(filter network nw-boot,$(2)),$(IMAGES_BUILD)/$(2)-hermit-pvh-ch,$(IMAGES_BUILD)/$(2)-hermit-pvh) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(if $(filter network nw-boot,$(2)),$(IMAGES_BUILD)/$(2)-hermit-pvh-ch,$(IMAGES_BUILD)/$(2)-hermit-pvh) \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-file $(OUT_DIR)/$(1)__firecracker-hermit.json \
	  $(5)

bench-$(1)-firecracker-hermit-sev: $(FIRECRACKER_BIN) $(SNP_DIRECT_BOOT_FW_BIN) $(IMAGES_BUILD)/$(2)-hermit-severifast $(IMAGES_BUILD)/$(2)-hermit-severifast.hash $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-hermit-sev \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image $(IMAGES_BUILD)/$(2)-hermit-severifast \
	  --kernel-hash $(IMAGES_BUILD)/$(2)-hermit-severifast.hash \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --loader $(SNP_DIRECT_BOOT_FW_BIN) \
	  --sev \
	  --out-file $(OUT_DIR)/$(1)__firecracker-hermit-sev.json \
	  $(5)

bench-$(1)-qemu-linux-ubuntu: $(IMAGES_BUILD)/$(2)-linux-ubuntu.qcow2 $(UBUNTU_VMLINUZ) $(UBUNTU_INITRAMFS) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --disk $(IMAGES_BUILD)/$(2)-linux-ubuntu.qcow2 \
	  --kernel $(UBUNTU_VMLINUZ) \
	  --initramfs $(UBUNTU_INITRAMFS) \
	  --out-file $(OUT_DIR)/$(1)__qemu-linux-ubuntu.json \
	  $(5)

bench-$(1)-firecracker-linux-ubuntu: $(FIRECRACKER_BIN) $(IMAGES_BUILD)/$(2)-linux-ubuntu-firecracker.raw $(UBUNTU_VMLINUX) $(UBUNTU_INITRAMFS) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-ubuntu \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --disk $(IMAGES_BUILD)/$(2)-linux-ubuntu-firecracker.raw \
	  --kernel $(UBUNTU_VMLINUX) \
	  --initramfs $(UBUNTU_INITRAMFS) \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-ubuntu.json \
	  $(5)

bench-$(1)-qemu-microvm-linux-minimal: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd-qemu-microvm.img $(IMAGES_BUILD)/linux-kernel/vmlinuz $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform qemu-microvm-minimal-linux \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(IMAGES_BUILD)/linux-kernel/vmlinuz \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd-qemu-microvm.img \
	  --out-file $(OUT_DIR)/$(1)__qemu-microvm-linux-minimal.json \
	  $(5)

bench-$(1)-firecracker-linux-minimal: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(IMAGES_BUILD)/linux-kernel/vmlinux-pvh $(FIRECRACKER_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-minimal \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(IMAGES_BUILD)/linux-kernel/vmlinux-pvh \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-minimal.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-firecracker-linux-minimal-severifast-bzimage: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev.hash $(FIRECRACKER_BIN) $(SNP_FW_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-minimal-severifast-bzimage \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev \
	  --kernel-hash $(IMAGES_BUILD)/linux-kernel/vmlinuz-sev.hash \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --initrd-hash $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --loader $(SNP_FW_BIN) \
	  --sev \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-minimal-severifast-bzimage.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-firecracker-linux-minimal-severifast-directboot: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash $(IMAGES_BUILD)/linux-kernel/vmlinux-sev $(IMAGES_BUILD)/linux-kernel/vmlinux-sev.hash $(FIRECRACKER_BIN) $(SNP_DIRECT_BOOT_FW_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-minimal-severifast-directboot \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(IMAGES_BUILD)/linux-kernel/vmlinux-sev \
	  --kernel-hash $(IMAGES_BUILD)/linux-kernel/vmlinux-sev.hash \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --initrd-hash $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --loader $(SNP_DIRECT_BOOT_FW_BIN) \
	  --sev \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-minimal-severifast-directboot.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-firecracker-linux-ubuntu-minimal:$(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(UBUNTU_VMLINUZ) $(FIRECRACKER_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-ubuntu-minimal \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(UBUNTU_VMLINUZ) \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-ubuntu-minimal.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-firecracker-linux-ubuntu-minimal-severifast-bzimage: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash $(UBUNTU_VMLINUZ) $(UBUNTU_VMLINUZ).hash $(FIRECRACKER_BIN) $(SNP_FW_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-ubuntu-minimal-severifast-bzimage \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(UBUNTU_VMLINUZ) \
	  --kernel-hash $(UBUNTU_VMLINUZ).hash \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --initrd-hash $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --loader $(SNP_FW_BIN) \
	  --sev \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-ubuntu-minimal-severifast-bzimage.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-firecracker-linux-ubuntu-minimal-severifast-directboot: $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash $(UBUNTU_VMLINUX) $(UBUNTU_VMLINUX).hash $(FIRECRACKER_BIN) $(SNP_DIRECT_BOOT_FW_BIN) $(if $(4),ensure-tap-devices,)
	@echo "=== Running $$@ (timeout $(6)s) ==="
	-$(7) timeout --foreground $(6) cargo run --release -- run \
	  --platform firecracker-linux-ubuntu-minimal-severifast-directboot \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel $(UBUNTU_VMLINUX) \
	  --kernel-hash $(UBUNTU_VMLINUX).hash \
	  --initramfs $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img \
	  --initrd-hash $(IMAGES_BUILD)/$(2)-linux-minimal-initrd.img.hash \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --loader $(SNP_DIRECT_BOOT_FW_BIN) \
	  --sev \
	  --out-file $(OUT_DIR)/$(1)__firecracker-linux-ubuntu-minimal-severifast-directboot.json \
	  $(5)
	scripts/kill-leftover.sh firecracker $$@ $(OUT_DIR)/leftover-processes.log

bench-$(1)-hermit: \
	bench-$(1)-uhyve-hermit \
	bench-$(1)-uhyve-sev-hermit \
	bench-$(1)-qemu-hermit \
	bench-$(1)-qemu-microvm-hermit \
	bench-$(1)-firecracker-hermit \
	bench-$(1)-firecracker-hermit-sev

bench-$(1)-linux-ubuntu: \
	bench-$(1)-qemu-linux-ubuntu \
	bench-$(1)-firecracker-linux-ubuntu

bench-$(1)-linux-minimal: \
	bench-$(1)-qemu-microvm-linux-minimal \
	bench-$(1)-firecracker-linux-minimal \
	bench-$(1)-firecracker-linux-minimal-severifast-bzimage \
	bench-$(1)-firecracker-linux-minimal-severifast-directboot \
	bench-$(1)-firecracker-linux-ubuntu-minimal \
	bench-$(1)-firecracker-linux-ubuntu-minimal-severifast-bzimage \
	bench-$(1)-firecracker-linux-ubuntu-minimal-severifast-directboot


bench-$(1)-tdx: \
	bench-$(1)-qemu-linux-ubuntu \
	bench-$(1)-qemu-microvm-linux-minimal \
	bench-$(1)-gramine-tdx \

endef

# ----------------------------------------------------------------

$(eval $(call BENCHMARK,hello,hello,$(HELLO_ITERATIONS),,--memory-mib $(HELLO_MEMORY_SIZES),$(BENCH_TIMEOUT_HELLO)))
$(eval $(call BENCHMARK,network-send,network,$(NETWORK_ITERATIONS),1,,$(BENCH_TIMEOUT_NETWORK)))
$(eval $(call BENCHMARK,network-receive,network,$(NETWORK_ITERATIONS),1,,$(BENCH_TIMEOUT_NETWORK)))
$(eval $(call BENCHMARK,nw-boot,nw-boot,$(NW_BOOT_ITERATIONS),1,--memory-mib $(NW_BOOT_MEMORY_SIZES),$(BENCH_TIMEOUT_NW_BOOT)))
$(eval $(call BENCHMARK,python,python,$(PYTHON_ITERATIONS),,,$(BENCH_TIMEOUT_PYTHON),,$(PYTHON_BUILD)/root-hermit))
$(eval $(call BENCHMARK,lighttpd-100,lighttpd,$(LIGHTTPD_ITERATIONS),1,--concurrency $(LIGHTTPD_CONCURRENCIES),$(BENCH_TIMEOUT_LIGHTTPD),,$(LIGHTTPD_BUILD)/root-hermit))
$(eval $(call BENCHMARK,lighttpd-10k,lighttpd,$(LIGHTTPD_ITERATIONS),1,--concurrency $(LIGHTTPD_CONCURRENCIES),$(BENCH_TIMEOUT_LIGHTTPD),,$(LIGHTTPD_BUILD)/root-hermit))
$(eval $(call BENCHMARK,valkey,valkey,$(VALKEY_ITERATIONS),1,--concurrency $(VALKEY_CONCURRENCIES),$(BENCH_TIMEOUT_VALKEY)))
$(eval $(call BENCHMARK,scaling,hello,$(SCALING_ITERATIONS),,--concurrency $(SCALING_CONCURRENCIES),$(BENCH_TIMEOUT_SCALING)))
$(eval $(call BENCHMARK,memory-overhead,memory-overhead,$(OVERHEAD_ITERATIONS),,--concurrency $(OVERHEAD_CONCURRENCIES),$(BENCH_TIMEOUT_MEMORY_OVERHEAD),systemd-run --user --scope -p MemoryAccounting=yes --quiet --))

bench-hello: bench-hello-hermit bench-hello-linux-ubuntu bench-hello-linux-minimal
bench-network-send: bench-network-send-hermit bench-network-send-linux-ubuntu bench-network-send-linux-minimal
bench-network-receive: bench-network-receive-hermit bench-network-receive-linux-ubuntu bench-network-receive-linux-minimal
bench-network: bench-network-send bench-network-receive
bench-nw-boot: bench-nw-boot-hermit bench-nw-boot-linux-ubuntu bench-nw-boot-linux-minimal

# Firecracker Hermit has no virtio-fs; python uses the minimal initrd guest only.
bench-python-hermit: \
	bench-python-uhyve-hermit \
	bench-python-qemu-hermit
#	bench-python-uhyve-snapshot-hermit
bench-python-linux-minimal: \
	bench-python-qemu-microvm-linux-minimal \
	bench-python-firecracker-linux-minimal
bench-python-linux-ubuntu: \
	bench-python-qemu-linux-ubuntu \
	bench-python-firecracker-linux-ubuntu
bench-python: bench-python-hermit bench-python-linux-ubuntu bench-python-linux-minimal
bench-lighttpd-uhyve-hermit: \
	bench-lighttpd-100-uhyve-hermit \
	bench-lighttpd-10k-uhyve-hermit
# Firecracker Hermit has no virtio-fs and there is no PVH lighttpd image, so the
# macro's bench-lighttpd-*-hermit aggregates are not used here.
LIGHTTPD_PLATFORMS := uhyve-hermit qemu-hermit qemu-linux-ubuntu firecracker-linux-ubuntu \
	qemu-microvm-linux-minimal firecracker-linux-minimal
bench-lighttpd: $(foreach size,100 10k,$(foreach p,$(LIGHTTPD_PLATFORMS),bench-lighttpd-$(size)-$(p)))
# No PVH valkey image, so the Hermit variants are uhyve and qemu only.
VALKEY_PLATFORMS := uhyve-hermit uhyve-sev-hermit qemu-hermit qemu-linux-ubuntu firecracker-linux-ubuntu \
	qemu-microvm-linux-minimal firecracker-linux-minimal
$(foreach p,$(VALKEY_PLATFORMS),$(eval bench-valkey-$(p): $(VALKEY_BUILD)/valkey-benchmark))
bench-valkey: $(foreach p,$(filter-out uhyve-sev-hermit,$(VALKEY_PLATFORMS)),bench-valkey-$(p))
bench-scaling: bench-scaling-hermit bench-scaling-linux-ubuntu bench-scaling-linux-minimal
bench-memory-overhead: bench-memory-overhead-hermit bench-memory-overhead-linux-ubuntu bench-memory-overhead-linux-minimal


bench-all: bench-hello bench-network bench-nw-boot bench-memory-overhead

# Requires an AMD SEV-SNP capable host.
bench-lighttpd-sev: bench-lighttpd-100-sev bench-lighttpd-10k-sev
bench-all-sev: bench-hello-sev bench-network-send-sev bench-network-receive-sev bench-nw-boot-sev \
	bench-scaling-sev bench-memory-overhead-sev

clean:
	$(SUDO_PREFIX) scripts/create_tap.sh --delete
	rm -rf \
	    images/hermit-loader-x86_64 \
	    images/hermit-loader-x86_64-fc \
	    $(IMAGES_TARGET) \
	    $(IMAGES_BUILD)

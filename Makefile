# Hypervisor benchmarking Makefile
# Guest images and hypervisor binaries are produced from external repositories.

UHYVE_REPO ?= ./uhyve
UHYVE_BIN := ./uhyve/target/release/uhyve
FIRECRACKER_BIN := ./firecracker-tools/firecracker-v1.15.1-x86_64

HELLO_ITERATIONS ?= 10
PYTHON_ITERATIONS ?= 10
NETWORK_ITERATIONS ?= 10
SCALING_ITERATIONS ?= 10
SCALING_CONCURRENCIES ?= 1,10,100,1000
OUT_DIR ?= results

RUST_STD_HERMIT_VERSION ?= 1.92.0
RUST_STD_HERMIT_URL := https://github.com/hermit-os/rust-std-hermit/releases/download/$(RUST_STD_HERMIT_VERSION)/rust-std-$(RUST_STD_HERMIT_VERSION)-x86_64-unknown-hermit.tar.gz
RUST_STD_HERMIT_STAMP := .rust-std-hermit-$(RUST_STD_HERMIT_VERSION).installed

# Kernel is built with 3/4 of the cores to avoid system lockup.
KERNEL_JOBS ?= $(shell n=$$(nproc 2>/dev/null || echo 4); echo $$((n>1?((n*3)/4):1)))
KERNEL_SRC := images/linux-kernel/linux-7.0.9
KERNEL_BUILD := $(abspath images/linux-kernel/build)
KERNEL_BUILD_PVH := $(abspath images/linux-kernel/build-pvh)

HELLO_LINUX_ELF := images/hello/target/release/hello-world
HELLO_LINUX_INITRD_ELF := images/hello/target/x86_64-unknown-linux-musl/release/hello-world
HELLO_LINUX_INITRD_CH_ELF := images/hello-pvh/target/x86_64-unknown-linux-musl/release/hello-world-pvh
NETWORK_LINUX_ELF := images/network/target/release/network-bench
ALMA_BASE_IMAGE := images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2

ALMA_VMLINUZ := images/linux-alma-extracted/vmlinuz
ALMA_VMLINUX := images/linux-alma-extracted/vmlinux
ALMA_INITRAMFS := images/linux-alma-extracted/initramfs.img

.PHONY: all bench-all check-deps ensure-tap-devices ensure-rust-musl ensure-rust-std-hermit \
	$(UHYVE_BIN) cloud-hypervisor-static

all: bench-all

check-deps:
	@command -v cargo >/dev/null || (echo "cargo missing" && exit 1)
	@command -v qemu-system-x86_64 >/dev/null || echo "warning: qemu-system-x86_64 not in PATH"

ensure-tap-devices:
	@test -e /sys/class/net/tap10 || (echo "Tap devices not found. Creating (scripts/create_tap.sh) ..." && sudo scripts/create_tap.sh)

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
	wget "https://cdn.kernel.org/pub/linux/kernel/v7.x/linux-7.0.9.tar.xz"
	tar xf linux-7.0.9.tar.xz

images/linux-kernel/vmlinuz images/linux-kernel/vmlinux &: $(KERNEL_SRC)
	@mkdir -p $(KERNEL_BUILD)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD) kvm_guest.config
	cd $(KERNEL_BUILD) && $(abspath $(KERNEL_SRC))/scripts/config -e CONFIG_BLK_DEV_INITRD
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD) olddefconfig
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD) -j$(KERNEL_JOBS)
	cp $(KERNEL_BUILD)/arch/x86/boot/bzImage images/linux-kernel/vmlinuz
	cp $(KERNEL_BUILD)/vmlinux images/linux-kernel/vmlinux

images/linux-kernel/vmlinux-pvh: $(KERNEL_SRC)
	@mkdir -p $(KERNEL_BUILD_PVH)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) kvm_guest.config
	cd $(KERNEL_BUILD_PVH) && $(abspath $(KERNEL_SRC))/scripts/config -e CONFIG_BLK_DEV_INITRD -e CONFIG_XEN -e CONFIG_XEN_PVH
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) olddefconfig
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) -j$(KERNEL_JOBS)
	cp $(KERNEL_BUILD_PVH)/vmlinux images/linux-kernel/vmlinux-pvh

# --- hypervisors ---

$(UHYVE_BIN):
	cargo build --release --manifest-path $(UHYVE_REPO)/Cargo.toml

uhyve: $(UHYVE_BIN)

cloud-hypervisor-static:
	wget https://github.com/cloud-hypervisor/cloud-hypervisor/releases/download/v52.0/cloud-hypervisor-static -O $@
	chmod +x $@

$(FIRECRACKER_BIN):
	wget https://github.com/firecracker-microvm/firecracker/releases/download/v1.15.1/firecracker-v1.15.1-x86_64.tgz -O firecracker.tgz
	tar -xzf firecracker.tgz
	mv release-v1.15.1-x86_64/ firecracker-tools
	rm firecracker.tgz

$(ALMA_BASE_IMAGE):
	wget https://repo.almalinux.org/almalinux/10/cloud/x86_64/images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2 -O $@

# --- images ---

images/hello-hermit: ensure-rust-std-hermit
	cd images/hello && cargo build --release --features uhyve --target x86_64-unknown-hermit
	cp images/hello/target/x86_64-unknown-hermit/release/hello-world $@

images/hello-hermit-snapshot: ensure-rust-std-hermit
	cd images/hello && cargo build --release --features snapshot --target x86_64-unknown-hermit
	cp images/hello/target/x86_64-unknown-hermit/release/hello-world $@

images/hello-hermit-pvh: ensure-rust-std-hermit
	cd images/hello-pvh && cargo rustc --release --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/hello-pvh/target/x86_64-unknown-hermit/release/hello-world-pvh $@

images/hello-hermit-pvh-cloud-hypervisor: ensure-rust-std-hermit
	cd images/hello-pvh && cargo rustc --release --features cloud-hypervisor --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/hello-pvh/target/x86_64-unknown-hermit/release/hello-world-pvh $@

$(HELLO_LINUX_ELF):
	cd images/hello && cargo build --release

$(HELLO_LINUX_INITRD_ELF): ensure-rust-musl
	cd images/hello && cargo build --release --features libc-debug-exit-shutdown --target x86_64-unknown-linux-musl

$(HELLO_LINUX_INITRD_CH_ELF): ensure-rust-musl
	cd images/hello-pvh && cargo build --release --features libc-debug-exit-shutdown,cloud-hypervisor --target x86_64-unknown-linux-musl

images/hello-linux-alma.qcow2: $(ALMA_BASE_IMAGE) $(HELLO_LINUX_ELF) images/hello/benchmark.service
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(HELLO_LINUX_ELF) images/hello/benchmark.service

images/hello-linux-alma-firecracker.qcow2: $(ALMA_BASE_IMAGE) $(HELLO_LINUX_ELF) images/hello/benchmark-firecracker.service
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(HELLO_LINUX_ELF) images/hello/benchmark-firecracker.service

images/hello-linux-alma-firecracker.raw: images/hello-linux-alma-firecracker.qcow2
	qemu-img convert -O raw $< $@

images/linux-alma-extracted/vmlinuz images/linux-alma-extracted/initramfs.img &: images/hello-linux-alma.qcow2
	@mkdir -p images/linux-alma-extracted
	virt-get-kernel -a $< -o images/linux-alma-extracted
	mv images/linux-alma-extracted/vmlinuz-* images/linux-alma-extracted/vmlinuz
	mv images/linux-alma-extracted/initramfs-*.img images/linux-alma-extracted/initramfs.img

$(ALMA_VMLINUX): $(ALMA_VMLINUZ) scripts/extract-vmlinux
	scripts/extract-vmlinux $< > $@

images/hello-linux-minimal-initrd.img: $(HELLO_LINUX_INITRD_ELF)
	stage=$$(mktemp -d) && \
	  cp $(HELLO_LINUX_INITRD_ELF) $$stage/init && \
	  (cd $$stage && echo init | cpio --quiet -H newc -o) | gzip -9 -n > $@ && \
	  rm -rf $$stage

images/hello-linux-minimal-initrd-cloud-hypervisor.img: $(HELLO_LINUX_INITRD_CH_ELF)
	stage=$$(mktemp -d) && \
	  cp $(HELLO_LINUX_INITRD_CH_ELF) $$stage/init && \
	  (cd $$stage && echo init | cpio --quiet -H newc -o) | gzip -9 -n > $@ && \
	  rm -rf $$stage

images/network-hermit: ensure-rust-std-hermit
	cd images/network && cargo build --release --features uhyve --target x86_64-unknown-hermit
	cp images/network/target/x86_64-unknown-hermit/release/network-bench $@

images/network-hermit-pvh: ensure-rust-std-hermit
	cd images/network-pvh && cargo rustc --release --features pci-network --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/network-pvh/target/x86_64-unknown-hermit/release/network-bench $@

images/network-hermit-pvh-cloud-hypervisor: ensure-rust-std-hermit
	cd images/network-pvh && cargo rustc --release --features pci-network,cloud-hypervisor --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/network-pvh/target/x86_64-unknown-hermit/release/network-bench $@

images/network-hermit-snapshot: ensure-rust-std-hermit
	cd images/network && HERMIT_GATEWAY="10.0.5.2" cargo build --release --features uhyve,snapshot --target x86_64-unknown-hermit
	cp images/network/target/x86_64-unknown-hermit/release/network-bench $@

$(NETWORK_LINUX_ELF):
	cd images/network && cargo build --release

$(NETWORK_LINUX_INITRD_ELF): ensure-rust-musl
	cd images/network && cargo build --release --features libc-debug-exit-shutdown --target x86_64-unknown-linux-musl

$(NETWORK_LINUX_INITRD_CH_ELF): ensure-rust-musl
	cd images/network-pvh && cargo build --release --features libc-debug-exit-shutdown,cloud-hypervisor --target x86_64-unknown-linux-musl

images/network-linux-alma.qcow2: $(ALMA_BASE_IMAGE) $(NETWORK_LINUX_ELF) images/network/benchmark.service
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(NETWORK_LINUX_ELF) images/network/benchmark.service

images/network-linux-alma-firecracker.qcow2: $(ALMA_BASE_IMAGE) $(NETWORK_LINUX_ELF) images/network/benchmark-firecracker.service
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(NETWORK_LINUX_ELF) images/network/benchmark-firecracker.service

images/network-linux-alma-firecracker.raw: images/network-linux-alma-firecracker.qcow2
	qemu-img convert -O raw $< $@

images/python-hermit:
	@test -e $@ || (echo "missing $@ — add a recipe or create the file" && exit 1)

images/python-linux-alma.qcow2:
	@test -e $@ || (echo "missing $@ — place Linux python qcow2 here" && exit 1)

images/hermit-loader-x86_64:
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64 -O $@

images/hermit-loader-x86_64-fc:
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64-fc -O $@

# -------------------------- benchmarks --------------------------
#
# Usage: $(call BENCHMARK,ID,IMAGE,ITERATIONS,NETWORK,OTHER_ARGS)
#   ID         — benchmark slug and target prefix (e.g. network-send)
#   IMAGE      — guest image stem under images/ (e.g. network for network-send)
#   NETWORK    — non-empty adds ensure-tap-devices
#   OTHER_ARGS — optional extra args passed to cargo run (e.g. --concurrency 10)

define BENCHMARK
bench-$(1)-uhyve-hermit: $(UHYVE_BIN) images/$(2)-hermit $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-uhyve-snapshot-hermit: $(UHYVE_BIN) images/$(2)-hermit-snapshot $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform uhyve-snapshot-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit-snapshot \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-qemu-hermit: images/$(2)-hermit images/hermit-loader-x86_64 $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform qemu-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit \
	  --loader images/hermit-loader-x86_64 \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-qemu-microvm-hermit: images/$(2)-hermit-pvh $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform qemu-microvm-hermit \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit-pvh \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-cloud-hypervisor-hermit: images/$(2)-hermit-pvh-cloud-hypervisor cloud-hypervisor-static $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit-pvh-cloud-hypervisor \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-firecracker-hermit: $(FIRECRACKER_BIN) images/$(2)-hermit-pvh $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --hermit-image images/$(2)-hermit-pvh \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-qemu-linux-alma: images/$(2)-linux-alma.qcow2 $(ALMA_VMLINUZ) $(ALMA_INITRAMFS) $(if $(4),ensure-tap-devices,)
	cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --disk images/$(2)-linux-alma.qcow2 \
	  --kernel $(ALMA_VMLINUZ) \
	  --initramfs $(ALMA_INITRAMFS) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-firecracker-linux-alma: $(FIRECRACKER_BIN) images/$(2)-linux-alma-firecracker.raw $(ALMA_VMLINUX) $(ALMA_INITRAMFS)
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --disk images/$(2)-linux-alma-firecracker.raw \
	  --kernel $(ALMA_VMLINUX) \
	  --initramfs $(ALMA_INITRAMFS) \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-cloud-hypervisor-linux-alma: cloud-hypervisor-static images/$(2)-linux-alma.qcow2 $(ALMA_VMLINUX) $(ALMA_INITRAMFS)
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --disk images/$(2)-linux-alma.qcow2 \
	  --kernel $(ALMA_VMLINUX) \
	  --initramfs $(ALMA_INITRAMFS) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-qemu-microvm-linux-minimal: images/$(2)-linux-minimal-initrd.img images/linux-kernel/vmlinuz
	cargo run --release -- run \
	  --platform qemu-microvm-minimal-linux \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel images/linux-kernel/vmlinuz \
	  --initramfs images/$(2)-linux-minimal-initrd.img \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-firecracker-linux-minimal: images/$(2)-linux-minimal-initrd.img images/linux-kernel/vmlinux $(FIRECRACKER_BIN)
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel images/linux-kernel/vmlinux \
	  --initramfs images/$(2)-linux-minimal-initrd.img \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-cloud-hypervisor-linux-minimal: images/$(2)-linux-minimal-initrd-cloud-hypervisor.img images/linux-kernel/vmlinux-pvh cloud-hypervisor-static
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark $(1) \
	  --iterations $(3) \
	  --kernel images/linux-kernel/vmlinux-pvh \
	  --initramfs images/$(2)-linux-minimal-initrd-cloud-hypervisor.img \
	  --out-dir $(OUT_DIR) \
	  $(5)

bench-$(1)-hermit: \
	bench-$(1)-uhyve-hermit \
	bench-$(1)-uhyve-snapshot-hermit \
	bench-$(1)-qemu-hermit \
	bench-$(1)-qemu-microvm-hermit \
	bench-$(1)-cloud-hypervisor-hermit \
	bench-$(1)-firecracker-hermit

bench-$(1)-linux-alma: \
	bench-$(1)-qemu-linux-alma \
	bench-$(1)-firecracker-linux-alma \
	bench-$(1)-cloud-hypervisor-linux-alma

bench-$(1)-linux-minimal: \
	bench-$(1)-qemu-microvm-linux-minimal \
	bench-$(1)-firecracker-linux-minimal \
	bench-$(1)-cloud-hypervisor-linux-minimal
endef

# ----------------------------------------------------------------

$(eval $(call BENCHMARK,hello,hello,$(HELLO_ITERATIONS),,))
$(eval $(call BENCHMARK,network-send,network,$(NETWORK_ITERATIONS),1,))
$(eval $(call BENCHMARK,network-receive,network,$(NETWORK_ITERATIONS),1,))
$(eval $(call BENCHMARK,python,python,$(PYTHON_ITERATIONS),,))
$(eval $(call BENCHMARK,scaling,hello,$(SCALING_ITERATIONS),,--concurrency $(SCALING_CONCURRENCIES),))

bench-hello: bench-hello-hermit bench-hello-linux-alma bench-hello-linux-minimal
bench-network-send-all: bench-network-send-hermit bench-network-send-linux-alma
bench-network-receive-all: bench-network-receive-hermit bench-network-receive-linux-alma
bench-network: bench-network-send-all bench-network-receive-all
bench-python: bench-python-uhyve-hermit bench-python-qemu-linux-alma
bench-scaling: bench-scaling-hermit bench-scaling-linux-alma bench-scaling-linux-minimal

bench-all: bench-hello bench-network bench-python

clean:
	sudo scripts/create_tap.sh --delete
	rm -rf images/hello-hermit \
	 images/hello-hermit-snapshot \
	 images/hello-hermit-pvh \
	 images/hello-hermit-pvh-cloud-hypervisor \
	 images/network-hermit \
	 images/network-hermit-snapshot \
	 images/hermit-loader-x86_64 \
	 images/hermit-loader-x86_64-fc

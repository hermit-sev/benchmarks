# Hypervisor benchmarking Makefile
# Guest images and hypervisor binaries are produced from external repositories.

UHYVE_REPO ?= ./uhyve
UHYVE_BIN := ./uhyve/target/release/uhyve
FIRECRACKER_BIN := ./firecracker-tools/firecracker-v1.15.1-x86_64

HELLO_ITERATIONS ?= 10
PYTHON_ITERATIONS ?= 10
SCALING_ITERATIONS ?= 5
SCALING_CONCURRENCY := 1 2 4 8
MEMORY_ITERATIONS ?= 10
NETWORK_ITERATIONS ?= 10
OUT_DIR ?= results

# Kernel is built with 3/4 of the cores to avoid system lockup.
KERNEL_JOBS ?= $(shell n=$$(nproc 2>/dev/null || echo 4); echo $$((n>1?((n*3)/4):1)))
KERNEL_SRC := images/linux-kernel/linux-7.0.9
KERNEL_BUILD := $(abspath images/linux-kernel/build)
KERNEL_BUILD_PVH := $(abspath images/linux-kernel/build-pvh)

HELLO_LINUX_ELF := images/hello-world/target/release/hello-world
HELLO_LINUX_INITRD_ELF := images/hello-world/target/x86_64-unknown-linux-musl/release/hello-world
HELLO_LINUX_INITRD_CH_ELF := images/hello-world-pvh/target/x86_64-unknown-linux-musl/release/hello-world-pvh
NW_BENCH_LINUX_ELF := images/network-bench/target/release/network-bench
ALMA_BASE_IMAGE := images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2

# The images are phony, despite being actual files, as rebuilding them using cargo has basically zero cost but ensures them being up to date.
.PHONY: all bench-all bench-hello-world bench-python bench-scaling check-deps \
	images/hello-hermit images/python-hermit images/alma-linux.qcow2 images/linux-python.qcow2 \
	images/minimal-linux.qcow2 images/hello-hermit-snapshot images/python-hermit images/hello-hermit-pvh \
	images/hello-hermit-pvh-cloud-hypervisor $(UHYVE_BIN) images/network-bench-hermit images/network-bench-hermit-snapshot images/network-bench-hermit-pvh images/network-bench-hermit-pvh-cloud-hypervisor

all: bench-all

check-deps:
	@command -v cargo >/dev/null || (echo "cargo missing" && exit 1)
	@command -v qemu-system-x86_64 >/dev/null || echo "warning: qemu-system-x86_64 not in PATH"

ensure-tap-devices:
	@test -e /sys/class/net/tap10 || (echo "Tap devices not found. Creating (scripts/create_tap.sh) ..." && sudo scripts/create_tap.sh)

ensure-rust-musl:
	rustup target add x86_64-unknown-linux-musl --toolchain 1.92.0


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

# out-of-tree vmlinux with PVH support
images/linux-kernel/vmlinux-pvh: $(KERNEL_SRC)
	@mkdir -p $(KERNEL_BUILD_PVH)
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) kvm_guest.config
	cd $(KERNEL_BUILD_PVH) && $(abspath $(KERNEL_SRC))/scripts/config -e CONFIG_BLK_DEV_INITRD -e CONFIG_XEN -e CONFIG_XEN_PVH
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) olddefconfig
	$(MAKE) -C $(KERNEL_SRC) O=$(KERNEL_BUILD_PVH) -j$(KERNEL_JOBS)
	cp $(KERNEL_BUILD_PVH)/vmlinux images/linux-kernel/vmlinux-pvh

# --- hypervisors ---

$(UHYVE_BIN): # $(UHYVE_REPO)/Cargo.toml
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

images/hello-hermit:
	@echo "Building images/hello-hermit"
	cd images/hello-world && cargo build --release --features uhyve --target x86_64-unknown-hermit
	cp images/hello-world/target/x86_64-unknown-hermit/release/hello-world $@

images/hello-hermit-snapshot:
	@echo "Building images/hello-hermit-snapshot"
	cd images/hello-world && cargo build --release --features snapshot --target x86_64-unknown-hermit
	cp images/hello-world/target/x86_64-unknown-hermit/release/hello-world $@

images/hello-hermit-pvh:
	@echo "Building images/hello-hermit-pvh"
	cd images/hello-world-pvh && cargo rustc --release --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/hello-world-pvh/target/x86_64-unknown-hermit/release/hello-world-pvh $@

images/hello-hermit-pvh-cloud-hypervisor:
	@echo "Building images/hello-hermit-pvh-cloud-hypervisor"
	cd images/hello-world-pvh && cargo rustc --release --features cloud-hypervisor --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/hello-world-pvh/target/x86_64-unknown-hermit/release/hello-world-pvh $@

$(HELLO_LINUX_ELF):
	cd images/hello-world && cargo build --release

$(HELLO_LINUX_INITRD_ELF): ensure-rust-musl
	cd images/hello-world && cargo build --release --features libc-debug-exit-shutdown --target x86_64-unknown-linux-musl

$(HELLO_LINUX_INITRD_CH_ELF): ensure-rust-musl
	cd images/hello-world-pvh && cargo build --release --features libc-debug-exit-shutdown,cloud-hypervisor --target x86_64-unknown-linux-musl

images/hello-linux-alma.qcow2: $(ALMA_BASE_IMAGE) $(HELLO_LINUX_ELF) images/hello-world/benchmark.service
	@echo "Building $@"
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(HELLO_LINUX_ELF) images/hello-world/benchmark.service

images/hello-linux-alma-firecracker.qcow2: $(ALMA_BASE_IMAGE) $(HELLO_LINUX_ELF) images/hello-world/benchmark-firecracker.service
	@echo "Building $@"
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(HELLO_LINUX_ELF) images/hello-world/benchmark-firecracker.service

# Firecracker cannot read qcow2; produce raw copies for the firecracker variant.
images/hello-linux-alma-firecracker.raw: images/hello-linux-alma-firecracker.qcow2
	@echo "Converting $< -> $@"
	qemu-img convert -O raw $< $@

# Extract the in-guest kernel and initramfs from the qcow2 via libguestfs.
images/hello-linux-alma-extracted/vmlinuz images/hello-linux-alma-extracted/initramfs.img &: images/hello-linux-alma.qcow2
	@echo "Extracting kernel and initramfs from $<"
	@mkdir -p images/hello-linux-alma-extracted
	virt-get-kernel -a $< -o images/hello-linux-alma-extracted
	mv images/hello-linux-alma-extracted/vmlinuz-* images/hello-linux-alma-extracted/vmlinuz
	mv images/hello-linux-alma-extracted/initramfs-*.img images/hello-linux-alma-extracted/initramfs.img

# Firecracker's ELF loader cannot read bzImage; decompress vmlinuz -> uncompressed vmlinux ELF.
images/hello-linux-alma-extracted/vmlinux: images/hello-linux-alma-extracted/vmlinuz scripts/extract-vmlinux
	@echo "Extracting uncompressed vmlinux from $<"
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

images/network-bench-hermit:
	@echo "Building images/network-bench-hermit"
	cd images/network-bench && cargo build --release --features uhyve --target x86_64-unknown-hermit
	cp images/network-bench/target/x86_64-unknown-hermit/release/network-bench $@

images/network-bench-hermit-pvh:
	@echo "Building images/network-bench-hermit-pvh"
	cd images/network-bench-pvh && cargo rustc --release --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/network-bench-pvh/target/x86_64-unknown-hermit/release/network-bench $@

images/network-bench-hermit-pvh-firecracker:
	@echo "Building images/network-bench-hermit-pvh-firecracker"
	cd images/network-bench-pvh && cargo rustc --release --features pci-network --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/network-bench-pvh/target/x86_64-unknown-hermit/release/network-bench $@

images/network-bench-hermit-pvh-cloud-hypervisor:
	@echo "Building $@"
	cd images/network-bench-pvh && cargo rustc --release --features pci-network,cloud-hypervisor --target x86_64-unknown-hermit -- -Crelocation-model=static
	cp images/network-bench-pvh/target/x86_64-unknown-hermit/release/network-bench $@

images/network-bench-hermit-snapshot:
	@echo "Building images/network-bench-hermit-snapshot"
	cd images/network-bench && HERMIT_GATEWAY="10.0.5.2" cargo build --release --features uhyve,snapshot --target x86_64-unknown-hermit
	cp images/network-bench/target/x86_64-unknown-hermit/release/network-bench $@

$(NW_BENCH_LINUX_ELF):
	@echo "Building $@"
	cd images/network-bench && cargo build --release

images/network-bench-linux-alma.qcow2: $(ALMA_BASE_IMAGE) $(NW_BENCH_LINUX_ELF) images/network-bench/benchmark.service
	@echo "Building $@"
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(NW_BENCH_LINUX_ELF) images/network-bench/benchmark.service

images/network-bench-linux-alma-firecracker.qcow2: $(ALMA_BASE_IMAGE) $(NW_BENCH_LINUX_ELF) images/network-bench/benchmark-firecracker.service
	@echo "Building $@"
	cp $(ALMA_BASE_IMAGE) $@
	scripts/virt-customize.sh $@ $(NW_BENCH_LINUX_ELF) images/network-bench/benchmark-firecracker.service

images/network-bench-linux-alma-firecracker.raw: images/network-bench-linux-alma-firecracker.qcow2
	@echo "Converting $< -> $@"
	qemu-img convert -O raw $< $@


images/python-hermit:
	@echo "Build images/python-hermit from your Hermit python guest repo."
	@test -e $@ || (echo "missing $@ — add a recipe or create the file" && exit 1)

images/linux-python.qcow2:
	@test -e $@ || (echo "missing $@ — place Linux python qcow2 here" && exit 1)

images/minimal-linux.qcow2:
	@test -e $@ || (echo "missing $@ — place minimal Linux qcow2 here" && exit 1)

images/hermit-loader-x86_64:
	@echo "Downloading hermit-loader-x86_64 to $@..."
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64 -O $@

images/hermit-loader-x86_64-fc:
	@echo "Downloading hermit-loader-x86_64-fc to $@..."
	wget https://github.com/hermit-os/loader/releases/download/v0.5.6/hermit-loader-x86_64-fc -O $@

# --- hello_world_duration ---

bench-hello-uhyve-hermit: $(UHYVE_BIN) images/hello-hermit
	cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-dir $(OUT_DIR)

bench-hello-uhyve-snapshot-hermit: $(UHYVE_BIN) images/hello-hermit-snapshot
	cargo run --release -- run \
	  --platform uhyve-snapshot-hermit \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit-snapshot \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-dir $(OUT_DIR)

bench-hello-qemu-hermit: images/hello-hermit images/hermit-loader-x86_64
	cargo run --release -- run \
	  --platform qemu-hermit \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit \
	  --loader images/hermit-loader-x86_64 \
	  --out-dir $(OUT_DIR)

bench-hello-qemu-microvm-hermit: images/hello-hermit-pvh
	cargo run --release -- run \
	  --platform qemu-microvm-hermit \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit-pvh \
	  --out-dir $(OUT_DIR)

bench-hello-cloud-hypervisor-hermit: images/hello-hermit-pvh-cloud-hypervisor cloud-hypervisor-static
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit-pvh-cloud-hypervisor \
	  --out-dir $(OUT_DIR)

bench-hello-firecracker-hermit: $(FIRECRACKER_BIN) images/hello-hermit-pvh
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --hermit-image images/hello-hermit-pvh \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-dir $(OUT_DIR)

bench-hello-hermit: bench-hello-uhyve-hermit bench-hello-uhyve-snapshot-hermit bench-hello-qemu-hermit bench-hello-qemu-microvm-hermit bench-hello-cloud-hypervisor-hermit bench-hello-firecracker-hermit

bench-hello-qemu-linux-alma: images/hello-linux-alma.qcow2
	cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --disk images/hello-linux-alma.qcow2 \
	  --out-dir $(OUT_DIR)

bench-hello-firecracker-linux-alma: $(FIRECRACKER_BIN) images/hello-linux-alma-firecracker.raw images/hello-linux-alma-extracted/vmlinux images/hello-linux-alma-extracted/initramfs.img
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --disk images/hello-linux-alma-firecracker.raw \
	  --kernel images/hello-linux-alma-extracted/vmlinux \
	  --initramfs images/hello-linux-alma-extracted/initramfs.img \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --out-dir $(OUT_DIR)

bench-hello-cloud-hypervisor-linux-alma: cloud-hypervisor-static images/hello-linux-alma.qcow2 images/hello-linux-alma-extracted/vmlinux images/hello-linux-alma-extracted/initramfs.img
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark hello-world-roundtrip \
	  --iterations $(HELLO_ITERATIONS) \
	  --disk images/hello-linux-alma.qcow2 \
	  --kernel images/hello-linux-alma-extracted/vmlinux \
	  --initramfs images/hello-linux-alma-extracted/initramfs.img \
	  --out-dir $(OUT_DIR)

bench-hello-linux-alma: bench-hello-qemu-linux-alma bench-hello-firecracker-linux-alma bench-hello-cloud-hypervisor-linux-alma

bench-hello-qemu-microvm-linux-minimal: images/hello-linux-minimal-initrd.img images/linux-kernel/vmlinuz
	cargo run --release -- run \
	   --platform qemu-microvm-minimal-linux \
	   --benchmark hello-world-roundtrip \
	   --iterations $(HELLO_ITERATIONS) \
	   --kernel images/linux-kernel/vmlinuz \
	   --initramfs images/hello-linux-minimal-initrd.img \
	   --out-dir $(OUT_DIR)

bench-hello-firecracker-linux-minimal: images/hello-linux-minimal-initrd.img images/linux-kernel/vmlinux
	cargo run --release -- run \
	   --platform firecracker \
	   --benchmark hello-world-roundtrip \
	   --iterations $(HELLO_ITERATIONS) \
	   --kernel images/linux-kernel/vmlinux \
	   --initramfs images/hello-linux-minimal-initrd.img \
	   --hypervisor-bin $(FIRECRACKER_BIN) \
	   --out-dir $(OUT_DIR)

bench-hello-cloud-hypervisor-linux-minimal: images/hello-linux-minimal-initrd-cloud-hypervisor.img images/linux-kernel/vmlinux-pvh cloud-hypervisor-static
	cargo run --release -- run \
	   --platform cloud-hypervisor \
	   --benchmark hello-world-roundtrip \
	   --iterations $(HELLO_ITERATIONS) \
	   --kernel images/linux-kernel/vmlinux-pvh \
	   --initramfs images/hello-linux-minimal-initrd-cloud-hypervisor.img \
	   --out-dir $(OUT_DIR)

bench-hello-linux-minimal: bench-hello-qemu-microvm-linux-minimal bench-hello-firecracker-linux-minimal bench-hello-cloud-hypervisor-linux-minimal

bench-hello: bench-hello-hermit bench-hello-linux-alma bench-hello-linux-minimal

# --- network_throughput (not yet implemented in hyperbench) ---

bench-network-receive-uhyve-hermit: images/network-bench-hermit $(UHYVE_BIN) ensure-tap-devices
	cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)
	
bench-network-send-uhyve-hermit: images/network-bench-hermit $(UHYVE_BIN) ensure-tap-devices
	cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-uhyve-hermit: bench-network-receive-uhyve-hermit bench-network-send-uhyve-hermit

bench-network-receive-uhyve-snapshot-hermit: images/network-bench-hermit-snapshot $(UHYVE_BIN) ensure-tap-devices
	cargo run --release -- run \
	  --platform uhyve-snapshot-hermit \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit-snapshot \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-send-uhyve-snapshot-hermit: images/network-bench-hermit-snapshot $(UHYVE_BIN) ensure-tap-devices
	cargo run --release -- run \
	  --platform uhyve-snapshot-hermit \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit-snapshot \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-uhyve-snapshot-hermit: bench-network-receive-uhyve-snapshot-hermit bench-network-send-uhyve-snapshot-hermit

bench-network-send-qemu-hermit: images/network-bench-hermit images/hermit-loader-x86_64 ensure-tap-devices
	cargo run --release -- run \
	  --platform qemu-hermit \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit \
	  --loader images/hermit-loader-x86_64 \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-receive-qemu-hermit: images/network-bench-hermit images/hermit-loader-x86_64 ensure-tap-devices
	cargo run --release -- run \
	  --platform qemu-hermit \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit \
	  --loader images/hermit-loader-x86_64 \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-qemu-hermit: bench-network-receive-qemu-hermit bench-network-send-qemu-hermit

bench-network-send-qemu-microvm-hermit: images/network-bench-hermit-pvh ensure-tap-devices
	cargo run --release -- run \
	  --platform qemu-microvm-hermit \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit-pvh \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-receive-qemu-microvm-hermit: images/network-bench-hermit-pvh ensure-tap-devices
	cargo run --release -- run \
	  --platform qemu-microvm-hermit \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit-pvh \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-qemu-microvm-hermit: bench-network-receive-qemu-microvm-hermit bench-network-send-qemu-microvm-hermit

bench-network-receive-firecracker-hermit: $(FIRECRACKER_BIN) images/network-bench-hermit-pvh-firecracker ensure-tap-devices
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit-pvh-firecracker \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-send-firecracker-hermit: $(FIRECRACKER_BIN) images/network-bench-hermit-pvh-firecracker ensure-tap-devices
	cargo run --release -- run \
	  --platform firecracker \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit-pvh-firecracker \
	  --hypervisor-bin $(FIRECRACKER_BIN) \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-firecracker-hermit: bench-network-receive-firecracker-hermit bench-network-send-firecracker-hermit

bench-network-receive-cloud-hypervisor-hermit: cloud-hypervisor-static images/network-bench-hermit-pvh-cloud-hypervisor ensure-tap-devices
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark network-throughput-receive \
	  --hermit-image images/network-bench-hermit-pvh-cloud-hypervisor \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-send-cloud-hypervisor-hermit: cloud-hypervisor-static images/network-bench-hermit-pvh-cloud-hypervisor ensure-tap-devices
	cargo run --release -- run \
	  --platform cloud-hypervisor \
	  --benchmark network-throughput-send \
	  --hermit-image images/network-bench-hermit-pvh-cloud-hypervisor \
	  --iterations $(NETWORK_ITERATIONS) \
	  --out-dir $(OUT_DIR)

bench-network-cloud-hypervisor-hermit: bench-network-receive-cloud-hypervisor-hermit bench-network-send-cloud-hypervisor-hermit


bench-network-send-qemu-linux-alma: images/network-bench-linux-alma.qcow2 images/hello-linux-alma-extracted/vmlinuz images/hello-linux-alma-extracted/initramfs.img
	cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark network-throughput-send \
	  --iterations $(NETWORK_ITERATIONS) \
	  --disk images/network-bench-linux-alma.qcow2 \
	  --kernel images/hello-linux-alma-extracted/vmlinuz \
	  --initramfs images/hello-linux-alma-extracted/initramfs.img \
	  --out-dir $(OUT_DIR)

bench-network-receive-qemu-linux-alma: images/network-bench-linux-alma.qcow2 images/hello-linux-alma-extracted/vmlinuz images/hello-linux-alma-extracted/initramfs.img
	cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark network-throughput-receive \
	  --iterations $(NETWORK_ITERATIONS) \
	  --disk images/network-bench-linux-alma.qcow2 \
	  --kernel images/hello-linux-alma-extracted/vmlinuz \
	  --initramfs images/hello-linux-alma-extracted/initramfs.img \
	  --out-dir $(OUT_DIR)

bench-network-hermit: bench-network-uhyve-hermit bench-network-uhyve-snapshot-hermit bench-network-qemu-hermit bench-network-qemu-microvm-hermit bench-network-firecracker-hermit bench-network-cloud-hypervisor-hermit

# --- python_roundtrip ---

bench-python-uhyve-hermit: build/uhyve/uhyve images/python-hermit
	cargo run --release -- run \
	  --platform uhyve-hermit \
	  --benchmark python-roundtrip \
	  --iterations $(PYTHON_ITERATIONS) \
	  --hermit-image images/python-hermit \
	  --hypervisor-bin $(UHYVE_BIN) \
	  --out-dir $(OUT_DIR)

bench-python-qemu-alma: images/linux-python.qcow2
	cargo run --release -- run \
	  --platform qemu-disk-linux \
	  --benchmark python-roundtrip \
	  --iterations $(PYTHON_ITERATIONS) \
	  --disk images/linux-python.qcow2 \
	  --out-dir $(OUT_DIR)

bench-python: bench-python-uhyve-hermit bench-python-qemu-alma

# --- scaling (dynamic targets per concurrency) ---

define bench_scaling_n
bench-scaling-$(2)-n$(1): images/alma-linux.qcow2
	cargo run --release -- run \
	  --platform $(2) \
	  --benchmark scaling \
	  --concurrency $(1) \
	  --iterations $(SCALING_ITERATIONS) \
	  --disk images/alma-linux.qcow2 \
	  --out-dir $(OUT_DIR)
endef

$(foreach n,$(SCALING_CONCURRENCY),$(eval $(call bench_scaling_n,$(n),qemu-alma-linux)))

SCALING_QEMU_ALMA_TARGETS := $(foreach n,$(SCALING_CONCURRENCY),bench-scaling-qemu-alma-linux-n$(n))
bench-scaling-qemu-alma: $(SCALING_QEMU_ALMA_TARGETS)

bench-scaling: bench-scaling-qemu-alma

# --- memory_overhead ---

bench-memory-qemu-alma: images/alma-linux.qcow2
	cargo run --release -- run \
	  --platform qemu-alma-linux \
	  --benchmark memory-overhead \
	  --iterations $(MEMORY_ITERATIONS) \
	  --disk images/alma-linux.qcow2 \
	  --out-dir $(OUT_DIR)

bench-all: bench-hello-world bench-python bench-scaling bench-memory-qemu-alma

clean:
	sudo scripts/create_tap.sh --delete
	rm -rf images/hello-hermit \
	 images/hello-hermit-snapshot \
	 images/hello-hermit-pvh \
	 images/hello-hermit-pvh-cloud-hypervisor \
	 images/network-bench-hermit \
	 images/network-bench-hermit-snapshot \
	 images/hermit-loader-x86_64 \
	 images/hermit-loader-x86_64-fc

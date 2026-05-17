# hyperbench

Hypervisor benchmarking harness for comparing Uhyve, QEMU, Firecracker, Cloud Hypervisor, libkrun, and related platforms.

## Benchmarks

| Name | Description |
|------|-------------|
| `hello_world_roundtrip` | Guest connects to host TCP port 8008 after boot; measure round-trip time |
| `python_roundtrip` | Same protocol with a Python guest image |
| `scaling` | Spawn N guests; measure time until all have connected (`--concurrency`) |
| `memory_overhead` | Guest RSS in bytes after ready signal |
| `network_throughput` | Not yet implemented |

## Platforms

Platform slugs follow `{hypervisor}-{guest-profile}`:

- `uhyve-hermit`, `uhyve-snapshot-hermit`
- `qemu-hermit`, `qemu-alma-linux`, `qemu-minimal-linux`
- `qemu-microvm-minimal-linux` (stub)
- `firecracker-minimal-linux` (stub)
- `cloud-hypervisor-alma-linux` (stub)
- `libkrun-alma-linux` (stub)

## CLI

```bash
cargo run --release -- run \
  --platform qemu-alma-linux \
  --benchmark hello-world-roundtrip \
  --iterations 20 \
  --disk images/alma-linux.qcow2 \
  --out-dir results
```

Guest artifacts (exactly one per run):

- `--hermit-image` — Hermit unikernel binary
- `--disk` — Linux qcow2 image
- `--linux-elf` — Linux kernel for direct boot

Uhyve platforms require `--hypervisor-bin` (e.g. `build/uhyve/uhyve`).

Scaling requires `--concurrency`.

## Makefile

```bash
make check-deps
make bench-hello-qemu-alma    # needs images/alma-linux.qcow2
make bench-hello-uhyve-hermit # needs build/uhyve/uhyve and images/hello-hermit
make bench-scaling            # uses SCALING_CONCURRENCY := 1 2 4 8
```

Image and hypervisor build recipes are placeholders until wired to your external guest repos. Place artifacts under `images/` or override targets in the Makefile.

## Results

JSON (and tidy CSV) under `--out-dir`:

- `{benchmark}__{platform}.json`
- `scaling__{platform}__n{N}.json` for scaling runs

Each file contains `samples[]`, `mean`, `stddev`, and `run_metadata`.

## Guest contract

Guests should connect to the host at `10.0.2.2:8008` (QEMU user networking) or the platform-equivalent host address and send one line of text after boot.

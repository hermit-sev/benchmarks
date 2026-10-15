# Hyperbench - A benchmark framwork for hypervisors-kernel combinations

- Hyperbench takes care of building the benchmarks, also on changes.
- Hyperbench helps tracking of not-yet-run targets
- Hyperbench properly executes the benchmarks (NUMA Pinning, timeouts, cleanups)

## Requirements

- cargo/rust
- xdd
- cargo install cargo-binutils
- ninja

## Usage

### List all benchmark targets:

```
> cargo run --release -- list

hello@uhyve.hermit
hello@uhyve.hermit.sev
hello@qemu.hermit
...
lighttpd-100@uhyve.hermit
lighttpd-100@uhyve.hermit.sev
lighttpd-100@qemu.hermit
lighttpd-100@qemu.linux-ubuntu
lighttpd-100@qemu-microvm.linux-minimal
...
```

List all benchmark targets that are not yet run:
```
> cargo run --release -- list --missing
lighttpd-100@qemu.hermit
lighttpd-100@qemu.linux-ubuntu
```

Also list not-possible benchmarks:

```
> cargo run --release -- list --all
python-phases@qemu-microvm.linux-minimal   runnable
python-phases@firecracker.hermit           unsupported: no container for flavor `hermit.pvh`
python-phases@firecracker.hermit.sev       unsupported: platform doesn't provide app-folder
python-phases@firecracker.linux-ubuntu     excluded: distro kernel without timing markers
```


### Run Benchmarks:

Results are stored as json files in `results/`.


Specific targets (here: `lighttpd-100@uhyve.hermit.sev` `hello@firecracker.linux-minimal`):

```
> cargo run --release -- run lighttpd-100@uhyve.hermit.sev hello@firecracker.linux-minimal
Selected 2 runs:
  hello@firecracker.linux-minimal
  lighttpd-100@uhyve.hermit.sev
...
```


Pattern matching:
```
> cargo run --release -- run lighttpd hermit 
Selected 6 runs:
  lighttpd-100@uhyve.hermit
  lighttpd-100@uhyve.hermit.sev
  lighttpd-100@qemu.hermit
  lighttpd-10k@uhyve.hermit
  lighttpd-10k@uhyve.hermit.sev
  lighttpd-10k@qemu.hermit

Building benchmark binaries:
[0/6] libhermit build/libhermit/uhyve/libhermit.a^C
...
```

Flags:

- `--verbose` adds build & benchmark output
- `--smoke` only runs a benchmark a single time. Useful for verification before committing to a (long) proper run.

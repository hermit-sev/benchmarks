mod benchmark;
mod hello_world_roundtrip;
mod memory_overhead;
mod network_throughput;
mod python_roundtrip;
mod scaling;

pub use benchmark::BenchmarkKind;

use anyhow::{bail, Result};

use crate::cli::RunArgs;
use crate::hypervisor::{HypervisorBackend, Platform, SpawnOpts, VmProcess};
use crate::result::BenchmarkResult;

pub fn run(args: &RunArgs) -> Result<BenchmarkResult> {
    use benchmark::Benchmark;
    use hello_world_roundtrip::HelloWorldRoundtrip;
    use memory_overhead::MemoryOverhead;
    use network_throughput::NetworkThroughput;
    use python_roundtrip::PythonRoundtrip;
    use scaling::Scaling;

    match args.benchmark {
        BenchmarkKind::HelloWorldRoundtrip => HelloWorldRoundtrip::run(args),
        BenchmarkKind::PythonRoundtrip => PythonRoundtrip::run(args),
        BenchmarkKind::Scaling => Scaling::run(args),
        BenchmarkKind::MemoryOverhead => MemoryOverhead::run(args),
        BenchmarkKind::NetworkThroughput => NetworkThroughput::run(args),
    }
}

pub(crate) fn criterion_name(
    slug: &str,
    platform: &Platform,
    concurrency: Option<usize>,
) -> String {
    benchmark::criterion_name(slug, platform, concurrency)
}

pub(crate) fn spawn_guest(
    backend: &dyn HypervisorBackend,
    args: &RunArgs,
    opts: &SpawnOpts,
) -> Result<VmProcess> {
    if let Some(app) = &args.hermit_image {
        if !backend.can_run_hermit() {
            bail!("platform does not support --hermit-image");
        }
        return backend.spawn_hermit_image(app, opts);
    }
    if let Some(disk) = &args.disk {
        if !backend.can_run_linux() {
            bail!("platform does not support --disk");
        }
        return backend.spawn_linux_image(disk, opts);
    }
    if let Some(kernel) = &args.linux_elf {
        if !backend.can_run_linux() {
            bail!("platform does not support --linux-elf");
        }
        return backend.spawn_linux_elf(kernel, opts);
    }
    bail!("one of --hermit-image, --disk, or --linux-elf is required");
}

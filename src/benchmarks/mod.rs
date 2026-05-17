mod hello_world_roundtrip;
mod memory_overhead;
mod network_throughput;
mod python_roundtrip;
mod roundtrip;
mod scaling;

use anyhow::{bail, Result};

use crate::cli::{BenchmarkKind, RunArgs};
use crate::hypervisor::{from_platform, HypervisorBackend, Platform, SpawnOpts, VmProcess};
use crate::result::BenchmarkResult;

pub fn run(args: &RunArgs) -> Result<BenchmarkResult> {
    match args.benchmark {
        BenchmarkKind::HelloWorldRoundtrip => hello_world_roundtrip::run(args),
        BenchmarkKind::PythonRoundtrip => python_roundtrip::run(args),
        BenchmarkKind::Scaling => scaling::run(args),
        BenchmarkKind::MemoryOverhead => memory_overhead::run(args),
        BenchmarkKind::NetworkThroughput => network_throughput::run(args),
    }
}

pub(crate) fn platform(args: &RunArgs) -> Result<Platform> {
    Platform::parse(&args.platform)
}

pub(crate) fn spawn_opts(args: &RunArgs) -> SpawnOpts {
    SpawnOpts {
        hypervisor_bin: args.hypervisor_bin.clone(),
        memory_mb: 2048,
    }
}

pub(crate) fn backend(args: &RunArgs) -> Result<Box<dyn HypervisorBackend>> {
    let platform = platform(args)?;
    let opts = spawn_opts(args);
    from_platform(platform, &opts)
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

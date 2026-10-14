//! Benchmarks that trace each VM with bpftrace (`sudo -n`) and report its boot/run
//! phases next to the total time.

use anyhow::{bail, Result};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::{from_platform, SpawnOpts};
use crate::result::BenchmarkResult;
use crate::vmtrace::{TracedRun, VmTracer};

use super::python::python_spawn_opts;
use super::Benchmark;

/// Phases of the `hello` app.
pub struct HelloPhases;

impl Benchmark for HelloPhases {
    fn slug() -> &'static str {
        "hello-phases"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        let mut opts = args.spawn_opts()?;
        opts.capture_guest_output = true;
        run::<Self>(args, &opts, "Hello world!")
    }
}

/// Phases of the `python` app.
pub struct PythonPhases;

impl Benchmark for PythonPhases {
    fn slug() -> &'static str {
        "python-phases"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        let opts = python_spawn_opts(args)?;
        run::<Self>(args, &opts, "Workload, Duration (s), Operations")
    }
}

/// Boots one VM per iteration, checks that its output contains `expected_output`, and
/// returns the total times with the traced phases.
fn run<B: Benchmark>(
    args: &BenchArgs,
    opts: &SpawnOpts,
    expected_output: &str,
) -> Result<BenchmarkResult> {
    if args.concurrency != 1 {
        bail!("{} only supports --concurrency 1", B::slug());
    }
    let backend = from_platform(args.platform()?, opts)?;

    let tracer = VmTracer::start()?;
    let mut traced = Vec::new();
    let name = B::criterion_name(&args.platform, None);
    let samples = criterion_runner::measure_time(&name, args.iterations, || {
        let spawned = backend.spawn_guest(opts)?;
        let pid = spawned.vm.pid();
        let output = spawned.vm.wait()?;
        let elapsed = spawned.vmm_spawn_start.elapsed();
        traced.push(TracedRun::new(pid, spawned.vmm_spawn_ns)?);
        let stdout = output.stdout.unwrap_or_default();
        assert!(stdout.contains(expected_output), "output: {stdout}");
        Ok(elapsed)
    })?;

    let mut result = B::into_result(
        args.platform.clone(),
        "seconds",
        args.iterations,
        samples,
        None,
    );
    result.phases = tracer.finish(&traced)?;
    Ok(result)
}

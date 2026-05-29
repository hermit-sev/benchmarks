use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::Benchmark;

pub struct Scaling;

impl Benchmark for Scaling {
    fn slug() -> &'static str {
        "scaling"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        let concurrency = args.concurrency;

        let platform = args.platform()?;
        let backend = args.backend()?;
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, Some(concurrency));
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            scaling_iteration(backend.as_ref(), &opts, concurrency)
                .with_context(|| format!("spawn {concurrency} instance(s)"))
        })?;

        Ok(Self::into_result(
            platform,
            "seconds",
            args.iterations,
            samples,
            Some(concurrency),
        ))
    }
}

fn scaling_iteration(
    backend: &dyn crate::hypervisor::HypervisorBackend,
    opts: &crate::hypervisor::SpawnOpts,
    concurrency: usize,
) -> Result<Duration> {
    if concurrency == 0 {
        bail!("concurrency must be at least 1");
    }

    let start = Instant::now();
    let mut vms = Vec::with_capacity(concurrency);
    for _ in 0..concurrency {
        let vm = backend
            .spawn_guest(opts)
            .context("spawn instance")?;
        vms.push(vm);
    }

    for vm in vms {
        let _output = vm.wait().context("wait for instance completion")?;
    }

    let elapsed = start.elapsed();
    Ok(elapsed)
}

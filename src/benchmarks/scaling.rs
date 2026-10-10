use std::time::Duration;

use anyhow::Context;
use anyhow::Result;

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
        if args.sev && concurrency > 500 {
            anyhow::bail!(
                "scaling is not supported with --sev (the number of SEV guests is limited)"
            );
        }

        let backend = args.backend()?;
        let opts = args.spawn_opts(None)?;

        let name = Self::criterion_name(&args.platform, Some(concurrency));
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            scaling_iteration(backend.as_ref(), &opts, concurrency)
                .with_context(|| format!("spawn {concurrency} instance(s)"))
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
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
    let batch = backend
        .spawn_guests(opts, concurrency)
        .context("spawn instances")?;
    let start = batch.vmm_spawn_start();
    batch.wait_all().context("wait for instance completion")?;
    Ok(start.elapsed())
}

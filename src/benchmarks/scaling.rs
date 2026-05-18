use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

use crate::cli::RunArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;
use crate::benchmarks::spawn_guest;

const LISTEN_PORT: u16 = 8008;

pub struct Scaling;

impl Benchmark for Scaling {
    fn slug() -> &'static str {
        "scaling"
    }

    fn run(args: &RunArgs) -> Result<BenchmarkResult> {
        let concurrency = args
            .concurrency
            .ok_or_else(|| anyhow::anyhow!("--concurrency is required for scaling benchmark"))?;

        let platform = args.platform()?;
        let backend = args.backend()?;
        let opts = args.spawn_opts();

        let name = Self::criterion_name(&platform, Some(concurrency));
        let samples = criterion_runner::measure(&name, args.iterations, || {
            scaling_iteration(backend.as_ref(), args, &opts, concurrency)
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
    args: &RunArgs,
    opts: &crate::hypervisor::SpawnOpts,
    concurrency: usize,
) -> Result<Duration> {
    if concurrency == 0 {
        bail!("concurrency must be at least 1");
    }

    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], LISTEN_PORT)))
        .context("bind TCP listener for scaling")?;

    let start = Instant::now();
    let vms: Vec<_> = (0..concurrency)
        .map(|_| spawn_guest(backend, args, opts))
        .collect::<Result<_>>()?;

    for i in 0..concurrency {
        let (stream, _) = listener
            .accept()
            .with_context(|| format!("wait for guest {i}/{concurrency}"))?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
    }

    let elapsed = start.elapsed();
    drop(vms);
    Ok(elapsed)
}

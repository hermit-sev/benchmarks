use anyhow::Result;

use crate::cli::RunArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::{backend, platform, spawn_opts};
use super::roundtrip::tcp_roundtrip_iteration;

pub fn run(args: &RunArgs) -> Result<BenchmarkResult> {
    let platform = platform(args)?;
    let backend = backend(args)?;
    let opts = spawn_opts(args);
    let benchmark = args.benchmark.slug();

    let name = format!("{benchmark}__{}", platform.slug());
    let samples = criterion_runner::measure(&name, args.iterations, || {
        tcp_roundtrip_iteration(backend.as_ref(), args, &opts)
    })?;

    Ok(BenchmarkResult::from_samples(
        benchmark,
        platform.slug(),
        "seconds",
        args.iterations,
        samples,
        args.concurrency,
    ))
}

use anyhow::Result;

use crate::cli::RunArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;

pub struct HelloWorldRoundtrip;

impl Benchmark for HelloWorldRoundtrip {
    fn slug() -> &'static str {
        "hello_world_roundtrip"
    }

    fn run(args: &RunArgs) -> Result<BenchmarkResult> {
        let platform = args.platform()?;
        let backend = args.backend()?;
        let opts = args.spawn_opts();

        let name = Self::criterion_name(&platform, args.concurrency);
        let samples = criterion_runner::measure(&name, args.iterations, || {
            panic!("not implemented");
            // tcp_roundtrip_iteration(backend.as_ref(), args, &opts)
        })?;

        Ok(Self::into_result(
            platform,
            "seconds",
            args.iterations,
            samples,
            args.concurrency,
        ))
    }
}

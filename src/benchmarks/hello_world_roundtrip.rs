use std::time::Instant;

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
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, args.concurrency);
        let samples = criterion_runner::measure(&name, args.iterations, || {
            Ok({
                let start = Instant::now();
                let mut vm = backend.spawn(&opts).unwrap();
                vm.child.wait().unwrap();
                start.elapsed()
            })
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

use std::time::Instant;

use anyhow::Result;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::Benchmark;

pub struct HelloWorldRoundtrip;

impl Benchmark for HelloWorldRoundtrip {
    fn slug() -> &'static str {
        "hello"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("hello benchmark only supports --concurrency 1");
        }
        let platform = args.platform()?;
        let backend = args.backend()?;
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, None);
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            Ok({
                let start = Instant::now();
                let vm = backend.spawn_guest(&opts)?;
                let _output = vm.wait()?;
                start.elapsed()
            })
        })?;

        Ok(Self::into_result(
            platform,
            "seconds",
            args.iterations,
            samples,
            None,
        ))
    }
}

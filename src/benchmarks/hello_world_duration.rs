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
        let backend = args.backend()?;
        let mut opts = args.spawn_opts()?;
        opts.capture_guest_output = true;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            Ok({
                let start = Instant::now();
                let vm = backend.spawn_guest(&opts)?;
                let output = vm.wait()?;
                let elapsed = start.elapsed();
                assert!(
                    output
                        .stdout
                        .as_ref()
                        .unwrap()
                        .contains("Hello world!"),
                    "output: {}",
                    output.stdout.unwrap()
                );
                elapsed
            })
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "seconds",
            args.iterations,
            samples,
            None,
        ))
    }
}

use std::time::Instant;

use anyhow::Result;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::from_platform;
use crate::result::BenchmarkResult;

use super::python_spawn::python_spawn_opts;
use super::Benchmark;

pub struct PythonRoundtrip;

impl Benchmark for PythonRoundtrip {
    fn slug() -> &'static str {
        "python"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("python benchmark only supports --concurrency 1");
        }

        let platform = args.platform()?;
        let opts = python_spawn_opts(args)?;
        let backend = from_platform(platform, &opts)?;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            Ok({
                let start = Instant::now();
                let vm = backend.spawn_guest(&opts)?;
                let output = vm.wait()?;
                assert!(
                    output
                        .stdout
                        .as_ref()
                        .unwrap()
                        .contains("Workload, Duration (s), Operations"),
                    "output: {}",
                    output.stdout.unwrap()
                );
                start.elapsed()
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

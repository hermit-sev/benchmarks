use anyhow::Result;

use crate::cli::RunArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;

pub struct PythonRoundtrip;

impl Benchmark for PythonRoundtrip {
    fn slug() -> &'static str {
        "python_roundtrip"
    }

    fn run(args: &RunArgs) -> Result<BenchmarkResult> {
        let platform = args.platform()?;
        // let backend = args.backend()?;
        // let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, args.concurrency);
        let samples = criterion_runner::measure(&name, args.iterations, || {
            unimplemented!()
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

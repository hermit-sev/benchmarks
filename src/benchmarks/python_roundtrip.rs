use anyhow::Result;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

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
        // let backend = args.backend()?;
        // let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            unimplemented!()
            // tcp_roundtrip_iteration(backend.as_ref(), args, &opts)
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

use anyhow::Result;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;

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
        // let backend = args.backend()?;
        // let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, None);
        let samples = criterion_runner::measure(&name, args.iterations, || {
            unimplemented!()
            // tcp_roundtrip_iteration(backend.as_ref(), args, &opts)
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

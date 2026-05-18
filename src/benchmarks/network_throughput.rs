use anyhow::{bail, Result};

use crate::cli::RunArgs;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;

pub struct NetworkThroughput;

impl Benchmark for NetworkThroughput {
    fn slug() -> &'static str {
        "network_throughput"
    }

    fn run(_args: &RunArgs) -> Result<BenchmarkResult> {
        bail!("network_throughput benchmark is not yet implemented");
    }
}

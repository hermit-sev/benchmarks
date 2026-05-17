use anyhow::{bail, Result};

use crate::cli::RunArgs;
use crate::result::BenchmarkResult;

pub fn run(_args: &RunArgs) -> Result<BenchmarkResult> {
    bail!("network_throughput benchmark is not yet implemented");
}

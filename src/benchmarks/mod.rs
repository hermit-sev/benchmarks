mod benchmark;
mod hello_world_duration;
mod memory_overhead;
mod network_throughput;
mod python_roundtrip;
mod scaling;

pub use benchmark::BenchmarkKind;

use anyhow::Result;

use crate::cli::BenchArgs;
use crate::result::BenchmarkResult;

pub fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
    use benchmark::Benchmark;
    use hello_world_duration::HelloWorldRoundtrip;
    use memory_overhead::MemoryOverhead;
    use network_throughput::{NetworkThroughputReceive, NetworkThroughputSend};
    use python_roundtrip::PythonRoundtrip;
    use scaling::Scaling;

    match args.benchmark {
        BenchmarkKind::HelloWorldRoundtrip => HelloWorldRoundtrip::run(args),
        BenchmarkKind::PythonRoundtrip => PythonRoundtrip::run(args),
        BenchmarkKind::Scaling => Scaling::run(args),
        BenchmarkKind::MemoryOverhead => MemoryOverhead::run(args),
        BenchmarkKind::NetworkThroughputReceive => NetworkThroughputReceive::run(args),
        BenchmarkKind::NetworkThroughputSend => NetworkThroughputSend::run(args),
    }
}

pub(crate) fn criterion_name(
    slug: &str,
    platform: &crate::hypervisor::Platform,
    concurrency: Option<usize>,
) -> String {
    benchmark::criterion_name(slug, platform, concurrency)
}

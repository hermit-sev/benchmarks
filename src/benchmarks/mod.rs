use crate::cli::BenchArgs;
use crate::hypervisor::Platform;
use crate::result::BenchmarkResult;
use anyhow::Result;
use clap::ValueEnum;

mod hello_world_duration;
mod memory_overhead;
mod nw_boot;
mod network_throughput;
mod python_roundtrip;
mod scaling;

pub fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
    use hello_world_duration::HelloWorldRoundtrip;
    use memory_overhead::MemoryOverhead;
    use nw_boot::NwBoot;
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
        BenchmarkKind::NwBoot => NwBoot::run(args),
    }
}

pub trait Benchmark {
    fn slug() -> &'static str;
    fn run(args: &BenchArgs) -> Result<BenchmarkResult>;

    fn criterion_name(platform: &Platform, concurrency: Option<usize>) -> String {
        crate::benchmarks::criterion_name(Self::slug(), platform, concurrency)
    }

    fn into_result(
        platform: Platform,
        unit: &'static str,
        iterations: usize,
        samples: Vec<f64>,
        concurrency: Option<usize>,
    ) -> BenchmarkResult {
        BenchmarkResult::from_samples(
            Self::slug(),
            platform.slug(),
            unit,
            iterations,
            samples,
            concurrency,
        )
    }
}

pub(crate) fn criterion_name(
    slug: &str,
    platform: &Platform,
    concurrency: Option<usize>,
) -> String {
    match concurrency {
        Some(n) => format!("{slug}__{}__n{n}", platform.slug()),
        None => format!("{slug}__{}", platform.slug()),
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum BenchmarkKind {
    #[value(name = "hello")]
    HelloWorldRoundtrip,
    #[value(name = "python")]
    PythonRoundtrip,
    Scaling,
    MemoryOverhead,
    #[value(name = "network-receive")]
    NetworkThroughputReceive,
    #[value(name = "network-send")]
    NetworkThroughputSend,
    #[value(name = "nw-boot")]
    NwBoot,
}

use anyhow::Result;

use crate::benchmarks::{
    hello_world_duration::HelloWorldRoundtrip,
    memory_overhead::MemoryOverhead,
    network_throughput::{NetworkThroughputReceive, NetworkThroughputSend},
    python_roundtrip::PythonRoundtrip,
    scaling::Scaling,
};
use crate::cli::BenchArgs;
use crate::hypervisor::Platform;
use crate::result::BenchmarkResult;
use clap::ValueEnum;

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
}

impl BenchmarkKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::HelloWorldRoundtrip => HelloWorldRoundtrip::slug(),
            Self::PythonRoundtrip => PythonRoundtrip::slug(),
            Self::Scaling => Scaling::slug(),
            Self::MemoryOverhead => MemoryOverhead::slug(),
            Self::NetworkThroughputReceive => NetworkThroughputReceive::slug(),
            Self::NetworkThroughputSend => NetworkThroughputSend::slug(),
        }
    }
}

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(name = "hyperbench", about = "Hypervisor benchmarking harness")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    Run(RunArgs),
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum BenchmarkKind {
    HelloWorldRoundtrip,
    PythonRoundtrip,
    Scaling,
    MemoryOverhead,
    NetworkThroughput,
}

impl BenchmarkKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::HelloWorldRoundtrip => "hello_world_roundtrip",
            Self::PythonRoundtrip => "python_roundtrip",
            Self::Scaling => "scaling",
            Self::MemoryOverhead => "memory_overhead",
            Self::NetworkThroughput => "network_throughput",
        }
    }
}

#[derive(Parser, Clone)]
pub struct RunArgs {
    #[arg(long)]
    pub platform: String,

    #[arg(long, value_enum)]
    pub benchmark: BenchmarkKind,

    #[arg(long)]
    pub iterations: usize,

    #[arg(long)]
    pub out_dir: PathBuf,

    #[arg(long)]
    pub hermit_image: Option<PathBuf>,

    #[arg(long)]
    pub disk: Option<PathBuf>,

    #[arg(long)]
    pub linux_elf: Option<PathBuf>,

    #[arg(long)]
    pub concurrency: Option<usize>,

    #[arg(long)]
    pub hypervisor_bin: Option<PathBuf>,
}

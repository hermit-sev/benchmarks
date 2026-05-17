mod benchmarks;
mod cli;
mod criterion_runner;
mod hypervisor;
mod result;

use anyhow::Context;
use clap::Parser;

use cli::{Cli, Command};
use result::BenchmarkResult;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Run(args) => {
            let benchmark_result = benchmarks::run(&args)?;
            let path = BenchmarkResult::default_output_path(
                &args.out_dir,
                &benchmark_result.benchmark,
                &benchmark_result.platform,
                benchmark_result.concurrency,
            );
            benchmark_result
                .export(&path)
                .with_context(|| format!("export results to {}", path.display()))?;
            println!("wrote {}", path.display());
        }
    }

    Ok(())
}

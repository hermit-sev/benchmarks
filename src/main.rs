mod benchmarks;
mod cli;
mod criterion_runner;
mod hypervisor;
mod result;

use anyhow::Context;
use clap::Parser;

use cli::BenchArgs;
use cli::{Cli, Command};
use result::BenchmarkResult;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Run(args) => {
            let requested_values: Vec<usize> = args.concurrency.clone().unwrap_or_else(|| vec![1]);

            for &n in &requested_values {
                let bench_args = BenchArgs::from_run_args(&args, n);
                let benchmark_result = benchmarks::run(&bench_args)?;

                let path = BenchmarkResult::default_output_path(
                    &bench_args.out_dir,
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
    }

    Ok(())
}

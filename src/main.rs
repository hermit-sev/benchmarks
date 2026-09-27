mod benchmarks;
mod cli;
mod criterion_runner;
mod hypervisor;
mod result;

use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::Parser;

use cli::BenchArgs;
use cli::{Cli, Command};

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Run(args) => {
            let requested_values: Vec<usize> = args.concurrency.clone().unwrap_or_else(|| vec![1]);
            let multi_concurrency = requested_values.len() > 1;

            for &n in &requested_values {
                let bench_args = BenchArgs::from_run_args(&args, n);
                let benchmark_result = benchmarks::run(&bench_args)?;

                for result in &benchmark_result {
                    let path = output_path(
                        &args.out_file,
                        &result.benchmark,
                        n,
                        multi_concurrency || benchmark_result.len() > 1,
                    );
                    result
                        .export(&path)
                        .with_context(|| format!("export results to {}", path.display()))?;

                    println!("wrote {}", path.display());
                }
            }
        }
    }

    Ok(())
}

fn output_path(base: &Path, name: &String, concurrency: usize, multi_output: bool) -> PathBuf {
    if !multi_output {
        return base.to_path_buf();
    }

    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let ext = base.extension().and_then(|s| s.to_str()).unwrap_or("json");
    parent.join(format!("{stem}_{name}__n{concurrency}.{ext}"))
}

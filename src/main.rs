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
            let concurrency_values: Vec<usize> = args.concurrency.clone().unwrap_or_else(|| vec![1]);
            let memory = args.memory_mib.clone().unwrap_or_else(|| vec![]);
            let multi_output = concurrency_values.len() > 1 || memory.len() > 1;

            let parameters = concurrency_values.iter()
                .flat_map(|&concurrency| {
                    if memory.is_empty() {
                        vec![(concurrency, None)]
                    } else {
                        memory.iter()
                            .map(|&mem| (concurrency, Some(mem)))
                            .collect()
                    }
                });

            for (concurrency, memory) in parameters {
                let bench_args = BenchArgs::from_run_args(&args, concurrency, memory);
                let benchmark_result = benchmarks::run(&bench_args)?;

                for result in &benchmark_result {
                    let path = output_path(
                        &args.out_file,
                        &result.benchmark,
                        concurrency,
                        memory,
                        multi_output || benchmark_result.len() > 1,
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

fn output_path(base: &Path, name: &String, concurrency: usize, memory: Option<u32>, multi_output: bool) -> PathBuf {
    if !multi_output {
        return base.to_path_buf();
    }

    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let ext = base.extension().and_then(|s| s.to_str()).unwrap_or("json");
    let memory = memory.map(|mem| format!("__m{mem}M")).unwrap_or_default();
    parent.join(format!("{stem}_{name}__n{concurrency}{memory}.{ext}"))
}

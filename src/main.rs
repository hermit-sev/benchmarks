mod benchmarks;
mod cli;
#[allow(dead_code)]
mod config;
mod criterion_runner;
mod hypervisor;
mod matrix;
mod ninja;
mod result;
mod runner;

use std::collections::HashSet;
use std::io::IsTerminal;

use anyhow::{bail, Context};
use clap::Parser;

use cli::{BenchArgs, Cli, Command, RunArgs};
use config::{paths, Config};
use matrix::{Entry, Filter, Status};
use ninja::Ninja;

const PINNED_CPUS: [usize; 2] = [0, 1];
const PINNED_NUMA_NODE: usize = 0;

/// Pins the current process to `PINNED_CPUS` and binds its memory to `PINNED_NUMA_NODE`.
/// Both settings are inherited by child processes and threads.
fn pin_process_to_host_cpus() -> anyhow::Result<()> {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        for cpu in PINNED_CPUS {
            libc::CPU_SET(cpu, &mut set);
        }
        if libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) != 0 {
            return Err(std::io::Error::last_os_error()).context("sched_setaffinity");
        }

        const MPOL_BIND: libc::c_long = 2;
        let nodemask: libc::c_ulong = 1 << PINNED_NUMA_NODE;
        let maxnode = libc::c_ulong::BITS as libc::c_ulong;
        if libc::syscall(libc::SYS_set_mempolicy, MPOL_BIND, &nodemask, maxnode) != 0 {
            return Err(std::io::Error::last_os_error()).context("set_mempolicy");
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    cli.set_globals();

    match cli.command {
        Command::List(args) => {
            let config = Config::load(&std::env::current_dir()?)?;
            let capabilities = matrix::machine_capabilities(&config.machine);
            let filters = Filter::parse_all(&config, &args.filters)?;
            let mut entries = matrix::select(matrix::build(&config, &capabilities), &filters);
            if args.missing {
                entries.retain(|e| !has_result(&config, e));
            }

            let width = entries.iter().map(|e| e.id.len()).max().unwrap_or(0);
            let colored = std::io::stdout().is_terminal();
            for entry in entries {
                match entry.status {
                    Status::Runnable if !args.all => println!("{}", entry.id),
                    _ if args.all && colored => println!("{:width$}  {:#}", entry.id, entry.status),
                    _ if args.all => println!("{:width$}  {}", entry.id, entry.status),
                    _ => {}
                }
            }
        }
        Command::Build { filters, missing } => {
            let config = Config::load(&std::env::current_dir()?)?;
            let entries = runnable_entries(&config, &filters, missing)?;
            build_artifacts(&config, &entries)?;
        }
        Command::Run { filters, missing } => {
            let config = Config::load(&std::env::current_dir()?)?;

            // Build a list of benchmarks to run
            let entries = runnable_entries(&config, &filters, missing)?;

            // Runs whose artifacts failed to build fail on their own, so the others still run.
            if let Err(error) = build_artifacts(&config, &entries) {
                eprintln!("warning: {error:#}");
            }

            // Actually run the benchmarks
            let outcomes = runner::run_all(&config, &entries)?;

            println!("\nSummary:");
            let width = entries.iter().map(|e| e.id.len()).max().unwrap_or(0);
            let colored = std::io::stdout().is_terminal();
            for (entry, outcome) in entries.iter().zip(&outcomes) {
                if colored {
                    println!("  {:width$}  {outcome:#}", entry.id);
                } else {
                    println!("  {:width$}  {outcome}", entry.id);
                }
            }
            let failed = outcomes.iter().filter(|o| !o.is_ok()).count();
            if failed > 0 {
                bail!("{failed} of {} runs failed", outcomes.len());
            }
        }
        Command::Exec { run_id } => {
            let config = Config::load(&std::env::current_dir()?)?;
            let entries = matrix::build(&config, &HashSet::new());
            let Some(entry) = entries.iter().find(|e| e.id == run_id) else {
                bail!("unknown run `{run_id}`");
            };
            if let Status::Unsupported(reason) = &entry.status {
                bail!("run `{run_id}` is unsupported: {reason}");
            }
            run_benchmark(&entry.invocation(&config)?.args)?;
        }
    }

    Ok(())
}

/// Whether the result file of `entry` exists.
fn has_result(config: &Config, entry: &Entry) -> bool {
    config.root.join(paths::result_path(&entry.id)).exists()
}

/// The runnable entries matching all `filters`, only those without a result if `missing`.
fn runnable_entries<'a>(
    config: &'a Config,
    filters: &[String],
    missing: bool,
) -> anyhow::Result<Vec<Entry<'a>>> {
    let capabilities = matrix::machine_capabilities(&config.machine);
    let filters = Filter::parse_all(config, filters)?;
    let entries: Vec<_> = matrix::select(matrix::build(config, &capabilities), &filters)
        .into_iter()
        .filter(|e| matches!(e.status, Status::Runnable))
        .filter(|e| !missing || !has_result(config, e))
        .collect();
    if entries.is_empty() {
        bail!("no runnable runs match; see `hyperbench list --all`");
    }
    println!("Selected {} runs:", entries.len());
    for entry in &entries {
        println!("  {}", entry.id);
    }
    println!();
    Ok(entries)
}

/// Builds everything the `entries` need.
fn build_artifacts(config: &Config, entries: &[Entry]) -> anyhow::Result<()> {
    let invocations = entries
        .iter()
        .map(|e| e.invocation(config))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let targets: Vec<_> = invocations.iter().flat_map(|i| i.artifacts()).collect();
    println!("Building benchmark binaries:");
    Ninja::generate(config).build(config, &targets)
}

/// Runs one benchmark with all its parameter combinations and writes the results.
fn run_benchmark(args: &RunArgs) -> anyhow::Result<()> {
    pin_process_to_host_cpus()?;
    let concurrency_values: Vec<usize> = args.concurrency.clone().unwrap_or_else(|| vec![1]);
    let memory = args.memory_mib.clone().unwrap_or_else(|| vec![]);

    let parameters = concurrency_values.iter().flat_map(|&concurrency| {
        if memory.is_empty() {
            vec![(concurrency, None)]
        } else {
            memory.iter().map(|&mem| (concurrency, Some(mem))).collect()
        }
    });

    let mut results = Vec::new();
    for (concurrency, memory) in parameters {
        let bench_args = BenchArgs::from_run_args(args, concurrency, memory);
        if let Some(mem) = memory {
            let min = bench_args.spawn_opts(None)?.guest.min_memory_mb();
            if mem < min {
                println!("skipping {mem} MiB: guest needs at least {min} MiB");
                continue;
            }
        }
        for mut result in benchmarks::run(&bench_args)? {
            result.memory_mib = memory;
            results.push(result);
        }
    }

    result::export(&results, &args.out_file)
        .with_context(|| format!("export results to {}", args.out_file.display()))?;
    println!("wrote {}", args.out_file.display());
    Ok(())
}

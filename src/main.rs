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
    pin_process_to_host_cpus()?;

    match cli.command {
        Command::Run(args) => {
            let concurrency_values: Vec<usize> = args.concurrency.clone().unwrap_or_else(|| vec![1]);
            let memory = args.memory_mib.clone().unwrap_or_else(|| vec![]);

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

            let mut results = Vec::new();
            for (concurrency, memory) in parameters {
                let bench_args = BenchArgs::from_run_args(&args, concurrency, memory);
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
        }
    }

    Ok(())
}

use anyhow::{Context, Result};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::Benchmark;

pub struct MemoryOverhead;

impl Benchmark for MemoryOverhead {
    fn slug() -> &'static str {
        "memory_overhead"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("memory_overhead benchmark only supports --concurrency 1");
        }
        let backend = args.backend()?;
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_memory(&name, args.iterations, || {
            one_iteration(backend.as_ref(), &opts)
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "bytes",
            args.iterations,
            samples,
            None,
        ))
    }
}

fn one_iteration(
    backend: &dyn crate::hypervisor::HypervisorBackend,
    opts: &crate::hypervisor::SpawnOpts,
) -> Result<u64> {
    let mut vm = backend.spawn_guest(opts)?;
    let pid = vm
        .pid()
        .context("memory_overhead requires a process-based hypervisor")?;

    let mut memory_vals = Vec::new();
    while !vm.is_finished()? {
        if let Ok(bytes) = guest_vsz_bytes(pid) {
            memory_vals.push(bytes);
        }
        thread::sleep(Duration::from_millis(100));
    }
    if memory_vals.is_empty() {
        return Err(anyhow::anyhow!("guest_vsz_bytes didn't return a valid value"));
    }

    let max_bytes = memory_vals.iter().max().unwrap() - (opts.memory_mb as u64 * 1024 * 1024);
    vm.wait()?;
    Ok(max_bytes)
}

/// Returns the virtual memory size of the guest in bytes.
fn guest_vsz_bytes(pid: u32) -> Result<u64> {
    let args = vec![
        "--no-header".into(),
        "-o".into(),
        "vsz".into(),
        format!("{}", pid),
    ];
    let output = Command::new("ps")
        .args(&args)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
        .wait_with_output()
        .unwrap()
        .stdout;
    let status = String::from_utf8(output)
        .unwrap()
        .trim()
        .to_string()
        .parse::<u64>()
        .unwrap();
    if status == 0 {
        return Err(anyhow::anyhow!("ps didn't return a valid value"));
    }
    return Ok(status * 1024);
}

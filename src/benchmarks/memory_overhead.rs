use std::fs;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};
use std::time::Instant;

use anyhow::{Context, Result};

use crate::cli::RunArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::{backend, platform, spawn_guest, spawn_opts};

const LISTEN_PORT: u16 = 8008;

pub fn run(args: &RunArgs) -> Result<BenchmarkResult> {
    let platform = platform(args)?;
    let backend = backend(args)?;
    let opts = spawn_opts(args);
    let benchmark = args.benchmark.slug();

    let name = format!("{benchmark}__{}", platform.slug());
    let samples = criterion_runner::measure_values(&name, args.iterations, || {
        one_iteration(backend.as_ref(), args, &opts)
    })?;

    Ok(BenchmarkResult::from_samples(
        benchmark,
        platform.slug(),
        "bytes",
        args.iterations,
        samples,
        args.concurrency,
    ))
}

fn one_iteration(
    backend: &dyn crate::hypervisor::HypervisorBackend,
    args: &RunArgs,
    opts: &crate::hypervisor::SpawnOpts,
) -> Result<f64> {
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], LISTEN_PORT)))
        .context("bind TCP listener for memory_overhead")?;

    let _start = Instant::now();
    let vm = spawn_guest(backend, args, opts)?;
    let pid = vm.child.id();

    let (stream, _) = listener.accept().context("wait for guest ready")?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let _ = reader.read_line(&mut line);

    let bytes = guest_rss_bytes(pid)?;
    drop(vm);
    Ok(bytes)
}

fn guest_rss_bytes(pid: u32) -> Result<f64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))
        .with_context(|| format!("read /proc/{pid}/status"))?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb = rest
                .split_whitespace()
                .next()
                .context("parse VmRSS")?
                .parse::<f64>()
                .context("parse VmRSS value")?;
            return Ok(kb * 1024.0);
        }
    }
    anyhow::bail!("VmRSS not found in /proc/{pid}/status");
}

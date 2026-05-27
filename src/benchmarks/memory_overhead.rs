use anyhow::{Context, Result};
use std::fs;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::benchmark::Benchmark;

const LISTEN_PORT: u16 = 8008;

pub struct MemoryOverhead;

impl Benchmark for MemoryOverhead {
    fn slug() -> &'static str {
        "memory_overhead"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("memory_overhead benchmark only supports --concurrency 1");
        }
        let platform = args.platform()?;
        let backend = args.backend()?;
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&platform, None);
        let samples = criterion_runner::measure_values(&name, args.iterations, || {
            one_iteration(backend.as_ref(), &opts)
        })?;

        Ok(Self::into_result(
            platform,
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
) -> Result<f64> {
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], LISTEN_PORT)))
        .context("bind TCP listener for memory_overhead")?;

    let vm = backend.spawn(opts)?;
    let pid = vm
        .pid()
        .context("memory_overhead requires a process-based hypervisor")?;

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

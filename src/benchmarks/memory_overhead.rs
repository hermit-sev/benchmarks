use anyhow::{Context, Result};
use std::time::Duration;
use std::{fs, thread};
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};
use std::process::{Command, Stdio};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::Benchmark;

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
        let backend = args.backend()?;
        let opts = args.spawn_opts()?;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_values(&name, args.iterations, || {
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
) -> Result<f64> {
    // let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], LISTEN_PORT)))
        // .context("bind TCP listener for memory_overhead")?;

    let vm = backend.spawn_guest(opts)?;
    let pid = vm
        .pid()
        .context("memory_overhead requires a process-based hypervisor")?;

    // let (stream, _) = listener.accept().context("wait for guest ready")?;
    // let mut reader = BufReader::new(stream);
    // let mut line = String::new();
    // let _ = reader.read_line(&mut line);
    thread::sleep(Duration::new(5,0));
    let total_memory = guest_vsz_bytes(pid)?;
    let vm_memory = opts.memory_mb as f64;
    let bytes = total_memory - vm_memory;
    drop(vm);
    Ok(bytes)
}

fn guest_vsz_bytes(pid: u32) -> Result<f64> {
    let args = vec![
        "--no-header".into(),
        "-o".into(), "vsz".into(),
        format!("{}", pid),
    ];
    let output = Command::new("ps").args(&args).stdout(Stdio::piped()).spawn().unwrap().wait_with_output().unwrap().stdout;
    let status = String::from_utf8(output).unwrap().trim().to_string().parse::<f64>().unwrap();
    return Ok(status*1024.0);

}

use crate::cli::BenchArgs;
use crate::hypervisor::{from_platform, SpawnOpts};
use crate::result::BenchmarkResult;
use anyhow::{Context, Result};
use clap::ValueEnum;
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

mod hello_world_duration;
mod lighttpd;
mod memory_overhead;
mod network_latency;
mod network_throughput;
mod nw_boot;
mod phases;
mod python;
mod scaling;
mod valkey;

/// Host-side gateway on the TAP bridge (`bridge0`).
pub const HERMIT_GATEWAY: &str = "10.0.5.2";
/// Guest address on the Hermit TAP network.
pub const HERMIT_IP: &str = "10.0.5.3";
pub const TAP_NAME: &str = "tap10";

/// Try connecting to `peer_addr` up to `attempts` times, with `attempt_timeout`
/// as the per-attempt connect cap.
pub fn connect_retry_timeout(
    peer_addr: &str,
    attempt_timeout: Duration,
    attempts: u32,
) -> Result<TcpStream> {
    let addr: SocketAddr = peer_addr
        .parse()
        .with_context(|| format!("parse {peer_addr} as SocketAddr"))?;
    let mut last_err = None;
    for i in 0..attempts {
        let start = Instant::now();
        match TcpStream::connect_timeout(&addr, attempt_timeout) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = Some(e),
        }
        let is_last = i + 1 == attempts;
        if !is_last {
            if let Some(remaining) = attempt_timeout.checked_sub(start.elapsed()) {
                thread::sleep(remaining);
            }
        }
    }
    Err(last_err.expect("attempts > 0")).with_context(|| {
        format!("connect to {peer_addr} after {attempts} attempts of {attempt_timeout:?}")
    })
}

/// Boots a fresh guest from `opts` for each iteration, waits until it
/// accepts connections on `port`, runs `measure` with the guest's `ip:port` and stops it.
pub fn measure_per_boot<T>(
    args: &BenchArgs,
    opts: &SpawnOpts,
    port: u16,
    mut measure: impl FnMut(&str) -> Result<T>,
) -> Result<Vec<T>> {
    let iterations = if crate::cli::smoke() { 1 } else { args.iterations };
    let addr = format!("{HERMIT_IP}:{port}");
    (0..iterations)
        .map(|_| {
            let backend = from_platform(args.platform()?, opts)?;
            let spawned = backend.spawn_guest(opts)?;
            // Distro guests boot systemd before the server comes up, so allow up to a minute.
            let result = connect_retry_timeout(&addr, Duration::from_secs(5), 12)
                .and_then(|_| measure(&addr));
            spawned.vm.kill()?;
            result
        })
        .collect()
}

pub fn run(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
    use hello_world_duration::HelloWorldRoundtrip;
    use lighttpd::{Lighttpd100, Lighttpd10k};
    use memory_overhead::MemoryOverhead;
    use network_latency::NetworkLatency;
    use network_throughput::{NetworkThroughputReceive, NetworkThroughputSend};
    use nw_boot::NwBoot;
    use phases::{HelloPhases, PythonPhases};
    use python::PythonRoundtrip;
    use scaling::Scaling;
    use valkey::Valkey;

    match args.benchmark {
        BenchmarkKind::HelloWorldRoundtrip => Ok(vec![HelloWorldRoundtrip::run(args)?]),
        BenchmarkKind::HelloPhases => Ok(vec![HelloPhases::run(args)?]),
        BenchmarkKind::PythonRoundtrip => Ok(vec![PythonRoundtrip::run(args)?]),
        BenchmarkKind::PythonPhases => Ok(vec![PythonPhases::run(args)?]),
        BenchmarkKind::Scaling => Ok(vec![Scaling::run(args)?]),
        BenchmarkKind::MemoryOverhead => Ok(vec![MemoryOverhead::run(args)?]),
        BenchmarkKind::NetworkThroughputReceive => Ok(vec![NetworkThroughputReceive::run(args)?]),
        BenchmarkKind::NetworkThroughputSend => Ok(vec![NetworkThroughputSend::run(args)?]),
        BenchmarkKind::NetworkLatency => Ok(vec![NetworkLatency::run(args)?]),
        BenchmarkKind::NwBoot => Ok(vec![NwBoot::run(args)?]),
        BenchmarkKind::Lighttpd100 => Ok(vec![Lighttpd100::run(args)?]),
        BenchmarkKind::Lighttpd10k => Ok(vec![Lighttpd10k::run(args)?]),
        BenchmarkKind::Valkey => Valkey::run(args),
    }
}

pub trait Benchmark {
    fn slug() -> &'static str;
    fn run(args: &BenchArgs) -> Result<BenchmarkResult>;

    fn criterion_name(platform_label: &str, concurrency: Option<usize>) -> String {
        crate::benchmarks::criterion_name(Self::slug(), platform_label, concurrency)
    }

    fn into_result(
        platform_label: impl Into<String>,
        unit: &'static str,
        iterations: usize,
        samples: Vec<f64>,
        concurrency: Option<usize>,
    ) -> BenchmarkResult {
        BenchmarkResult::from_samples(
            Self::slug(),
            platform_label,
            unit,
            iterations,
            samples,
            concurrency,
        )
    }
}

pub(crate) fn criterion_name(
    slug: &str,
    platform_label: &str,
    concurrency: Option<usize>,
) -> String {
    match concurrency {
        Some(n) => format!("{slug}__{platform_label}__n{n}"),
        None => format!("{slug}__{platform_label}"),
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum BenchmarkKind {
    #[value(name = "hello")]
    HelloWorldRoundtrip,
    #[value(name = "hello-phases")]
    HelloPhases,
    #[value(name = "python")]
    PythonRoundtrip,
    #[value(name = "python-phases")]
    PythonPhases,
    Scaling,
    #[value(name = "memory-overhead")]
    MemoryOverhead,
    #[value(name = "network-receive")]
    NetworkThroughputReceive,
    #[value(name = "network-send")]
    NetworkThroughputSend,
    #[value(name = "network-latency")]
    NetworkLatency,
    #[value(name = "nw-boot")]
    NwBoot,
    #[value(name = "lighttpd-100")]
    Lighttpd100,
    #[value(name = "lighttpd-10k")]
    Lighttpd10k,
    Valkey,
}

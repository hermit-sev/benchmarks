use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use regex::Regex;

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::{from_platform, HypervisorBackend, NetworkConfig, SpawnOpts};
use crate::result::BenchmarkResult;

use super::Benchmark;

/// Host-side gateway on the TAP bridge (`bridge0`).
const HERMIT_GATEWAY: &str = "10.0.5.2";
/// Guest address on the Hermit TAP network.
const HERMIT_IP: &str = "10.0.5.3";
const TAP_NAME: &str = "tap10";
const BENCH_PORT: u16 = 9975;
const TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub struct NetworkThroughputReceive;

impl Benchmark for NetworkThroughputReceive {
    fn slug() -> &'static str {
        "network-receive"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("network benchmarks only support --concurrency 1");
        }
        let platform = args.platform()?;
        let mut opts = network_spawn_opts(
            args,
            ["--", "testname=receive_bench", "test_argument="]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        )?;

        opts.network = Some(NetworkConfig::Tap {
            name: "tap11".to_string(),
        });
        opts.capture_guest_output = true;
        let backend = from_platform(platform, &opts)?;

        let name = Self::criterion_name(&args.platform, None);

        let samples = criterion_runner::measure_throughput(&name, args.iterations, || {
            let mut opts = opts.clone();
            opts.ip_addr = Some(HERMIT_IP.to_string());
            perform_guest_receive_benchmark(backend.as_ref(), &opts)
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "bits/s",
            args.iterations,
            samples,
            None,
        ))
    }
}

pub struct NetworkThroughputSend;

impl Benchmark for NetworkThroughputSend {
    fn slug() -> &'static str {
        "network-send"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("network benchmarks only support --concurrency 1");
        }
        let platform = args.platform()?;
        let test_argument = format!("{HERMIT_GATEWAY}:{BENCH_PORT}/{TOTAL_BYTES}");
        let mut opts = network_spawn_opts(
            args,
            [
                "--",
                "testname=send_bench",
                &format!("test_argument={test_argument}"),
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        )?;

        opts.network = Some(NetworkConfig::Tap {
            name: "tap11".to_string(),
        });
        opts.capture_guest_output = true;
        let backend = from_platform(platform, &opts)?;

        let name = Self::criterion_name(&args.platform, None);

        let samples = criterion_runner::measure_throughput(&name, args.iterations, || {
            let mut opts = opts.clone();
            opts.ip_addr = Some(HERMIT_IP.to_string());
            perform_guest_send_benchmark(backend.as_ref(), &opts)
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "bits/s",
            args.iterations,
            samples,
            None,
        ))
    }
}

fn network_spawn_opts(args: &BenchArgs, kernel_args: Vec<String>) -> Result<SpawnOpts> {
    let mut opts = args.spawn_opts()?;
    opts.memory_mb = 2048;
    opts.network = Some(NetworkConfig::Tap {
        name: TAP_NAME.to_string(),
    });
    opts.kernel_args = kernel_args;
    opts.capture_guest_output = true;
    Ok(opts)
}

/// Guest receives; host sends `TOTAL_BYTES` to the guest listener.
fn perform_guest_receive_benchmark(
    backend: &dyn HypervisorBackend,
    opts: &SpawnOpts,
) -> Result<u64> {
    // println!("Performing guest receive benchmark with {TOTAL_BYTES} bytes");
    let peer = format!("{ip}:{BENCH_PORT}", ip = opts.ip_addr.as_ref().unwrap());

    let spawned = backend.spawn_guest(opts)?;
    let host = thread::spawn(move || host_send(&peer, TOTAL_BYTES));
    let output = spawned.vm.wait()?;
    host.join()
        .map_err(|_| anyhow::anyhow!("host send thread panicked"))??;

    let stdout = output
        .stdout
        .with_context(|| "guest produced no stdout (set capture_guest_output on SpawnOpts)")?;
    let bps = parse_guest_throughput(&stdout, "receiving")?;
    Ok(bps.round() as u64)
}

/// Guest sends; host receives on the TAP gateway address.
fn perform_guest_send_benchmark(backend: &dyn HypervisorBackend, opts: &SpawnOpts) -> Result<u64> {
    let bind_addr = format!("{HERMIT_GATEWAY}:{BENCH_PORT}");
    let host = thread::spawn(move || host_receive(&bind_addr));

    let spawned = backend.spawn_guest(opts)?;
    let output = spawned.vm.wait()?;
    let host_result = host
        .join()
        .map_err(|_| anyhow::anyhow!("host receive thread panicked"))?;

    if let Err(e) = host_result.as_ref() {
        println!("host receive thread error: {e:#}");
    }

    let stdout = output
        .stdout
        .with_context(|| "guest produced no stdout (set capture_guest_output on SpawnOpts)")?;
    let bps = parse_guest_throughput(&stdout, "sending")?;
    if let Err(_e) = host_result {
        println!("Lucky: Output was still valid");
        // println!("Output: {stdout}");
    }
    Ok(bps.round() as u64)
}

fn host_send(peer_addr: &str, total_bytes: u64) -> Result<()> {
    let mut stream = connect_retry_timeout(peer_addr, Duration::from_secs(5), 6)?;
    let buf = vec![0u8; 64 * 1024];
    let mut sent: u64 = 0;

    while sent < total_bytes {
        let remaining = (total_bytes - sent) as usize;
        let to_send = remaining.min(buf.len());
        sent += stream
            .write(&buf[..to_send])
            .context("write payload to guest")? as u64;
    }
    stream.flush().context("flush send stream")?;

    stream
        .shutdown(Shutdown::Write)
        .context("half-close send stream")
}

/// Try connecting to `peer_addr` up to `attempts` times, with `attempt_timeout`
/// as the per-attempt connect cap.
fn connect_retry_timeout(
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

fn host_receive(bind_addr: &str) -> Result<()> {
    let listener = TcpListener::bind(bind_addr)
        .with_context(|| format!("bind TCP listener on {bind_addr}"))?;
    let (mut stream, _peer) = listener.accept().context("accept guest connection")?;
    stream
        .set_nodelay(true)
        .context("enable TCP_NODELAY on accepted stream")?;

    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .context("set read timeout on accepted stream")?;

    let mut buf = vec![0u8; 8192];
    let mut received = 0u64;
    loop {
        let n = stream.read(&mut buf).context(format!(
            "read from guest failed after {received} bytes. timed out?"
        ))?;
        if n == 0 {
            break;
        }
        received += n as u64;
    }
    Ok(())
}

fn parse_guest_throughput(output: &str, label: &str) -> Result<f64> {
    let re = Regex::new(&format!(
        r"Throughput \({label}\):\s*([0-9]+(?:\.[0-9]+)?)\s+Mbit/s"
    ))
    .context("compile throughput regex")?;
    let caps = re
        .captures(output)
        .with_context(|| format!("no guest throughput ({label}) line in VM output"))?;
    let mbit_per_sec: f64 = caps[1].parse().context("parse guest Mbit/s value")?;
    Ok(mbit_per_sec * 1_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_receive_line() {
        let output = "Throughput (receiving): 123.45 Mbit/s\n";
        let bps = parse_guest_throughput(output, "receiving").unwrap();
        assert!((bps - 123_450_000.0).abs() < 1.0);
    }

    #[test]
    fn parse_send_line() {
        let output = "Throughput (sending): 456.78 Mbit/s\n";
        let bps = parse_guest_throughput(output, "sending").unwrap();
        assert!((bps - 456_780_000.0).abs() < 1.0);
    }
}

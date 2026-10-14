use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use criterion::Criterion;

use crate::cli::BenchArgs;
use crate::hypervisor::{from_platform, NetworkConfig};
use crate::result::{percentile, BenchmarkResult, BoxplotStats};

use super::network_throughput::network_spawn_opts;
use super::{connect_retry_timeout, Benchmark, HERMIT_IP};

const BENCH_PORT: u16 = 9975;
const MSG_BYTES: usize = 1;
const DEFAULT_MEASUREMENT_TIME: Duration = Duration::from_secs(15);
const SMOKE_ROUNDS: usize = 100;

/// TCP round-trip latency between host and a guest echo server. Criterion
/// drives warmup and the number of round trips; each round trip is timed
/// individually for the percentiles and the boxplot.
pub struct NetworkLatency;

impl Benchmark for NetworkLatency {
    fn slug() -> &'static str {
        "network-latency"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("network benchmarks only support --concurrency 1");
        }
        let platform = args.platform()?;
        let mut opts = network_spawn_opts(
            args,
            ["--", "testname=latency_bench", "test_argument="]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        )?;
        opts.network = Some(NetworkConfig::Tap {
            name: "tap11".to_string(),
        });
        opts.ip_addr = Some(HERMIT_IP.to_string());
        let backend = from_platform(platform, &opts)?;

        let spawned = backend.spawn_guest(&opts)?;
        let peer = format!("{HERMIT_IP}:{BENCH_PORT}");
        let mut stream = match connect_retry_timeout(&peer, Duration::from_secs(5), 6) {
            Ok(stream) => stream,
            Err(e) => {
                spawned.vm.kill()?;
                return Err(e);
            }
        };
        stream.set_nodelay(true).context("enable TCP_NODELAY")?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .context("set read timeout")?;

        let name = Self::criterion_name(&args.platform, None);
        let batches = if crate::cli::smoke() {
            vec![(0..SMOKE_ROUNDS)
                .map(|_| round_trip(&mut stream))
                .collect::<Result<Vec<_>>>()?]
        } else {
            measure_batches(
                &name,
                args.iterations,
                args.measurement_time.unwrap_or(DEFAULT_MEASUREMENT_TIME),
                &mut stream,
            )
        };

        stream
            .shutdown(Shutdown::Write)
            .context("half-close latency stream")?;
        spawned.vm.wait()?;

        let mut rtts: Vec<f64> = batches.into_iter().flatten().collect();
        rtts.sort_by(f64::total_cmp);
        println!(
            "{name}: {} round trips, p50 {:.3} µs, p99 {:.3} µs",
            rtts.len(),
            percentile(&rtts, 50.0) * 1e6,
            percentile(&rtts, 99.0) * 1e6,
        );

        let mut result = Self::into_result(
            args.platform.clone(),
            "seconds",
            args.iterations,
            Vec::new(),
            None,
        );
        result.p50 = Some(percentile(&rtts, 50.0));
        result.p99 = Some(percentile(&rtts, 99.0));
        result.boxplot = Some(BoxplotStats::from_sorted(&rtts));
        Ok(result)
    }
}

/// Lets Criterion run round trips over `stream` and returns the individual
/// round-trip times in seconds, one batch per Criterion sample. Warmup round
/// trips are not included.
fn measure_batches(
    name: &str,
    sample_size: usize,
    measurement_time: Duration,
    stream: &mut TcpStream,
) -> Vec<Vec<f64>> {
    let mut batches: Vec<Vec<f64>> = Vec::new();
    let mut criterion = Criterion::default()
        .sample_size(sample_size)
        .measurement_time(measurement_time)
        .without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let batch = (0..iters)
                .map(|_| {
                    round_trip(stream)
                        .unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"))
                })
                .collect::<Vec<_>>();
            let total = Duration::from_secs_f64(batch.iter().sum());
            batches.push(batch);
            total
        });
    });

    // The measurement phase issues exactly `sample_size` calls after warmup.
    batches.split_off(batches.len() - sample_size)
}

/// Sends one message and waits for its echo; returns the round-trip time in seconds.
fn round_trip(stream: &mut TcpStream) -> Result<f64> {
    let wbuf = [0u8; MSG_BYTES];
    let mut rbuf = [0u8; MSG_BYTES];
    let start = Instant::now();
    stream.write_all(&wbuf).context("send to guest")?;
    stream.read_exact(&mut rbuf).context("receive echo")?;
    Ok(start.elapsed().as_secs_f64())
}

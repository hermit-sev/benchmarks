use std::sync::mpsc;
use std::thread;
use std::{env, time::Duration};

use anyhow::{anyhow, Result};

use crate::hypervisor::kill_tracked_guests;
use criterion::measurement::{Measurement, ValueFormatter};
use criterion::Criterion;

#[derive(Default, Clone, Copy)]
pub struct ThroughputMeasurement;

impl Measurement for ThroughputMeasurement {
    type Intermediate = ();
    type Value = u64;

    fn start(&self) -> Self::Intermediate {}

    fn end(&self, _i: Self::Intermediate) -> Self::Value {
        unreachable!("This measurement uses iter_custom")
    }

    fn add(&self, v1: &Self::Value, v2: &Self::Value) -> Self::Value {
        *v1 + *v2
    }

    fn zero(&self) -> Self::Value {
        0
    }

    fn to_f64(&self, value: &Self::Value) -> f64 {
        *value as f64
    }

    fn formatter(&self) -> &dyn ValueFormatter {
        &ThroughputFormatter
    }
}

struct ThroughputFormatter;

impl ValueFormatter for ThroughputFormatter {
    fn scale_values(&self, typical_value: f64, values: &mut [f64]) -> &'static str {
        let (factor, unitstr) = match typical_value {
            0.0..1000.0 => (1.0, "bits/s"),
            1000.0..1000000.0 => (1000.0, "Kbits/s"),
            1000000.0..1000000000.0 => (1000000.0, "Mbits/s"),
            1000000000.0.. => (1000000000.0, "Gbits/s"),
            _ => unreachable!("Negative Throughput???"),
        };
        values.iter_mut().for_each(|v| *v /= factor);
        unitstr
    }

    fn scale_throughputs(
        &self,
        _typical_value: f64,
        _throughput: &criterion::Throughput,
        _throughputs: &mut [f64],
    ) -> &'static str {
        "bits/s"
    }

    fn scale_for_machines(&self, _values: &mut [f64]) -> &'static str {
        "bits/s"
    }
}

/// Criterion measurement for memory samples in bytes.
#[derive(Default, Clone, Copy)]
pub struct MemoryMeasurement;

impl Measurement for MemoryMeasurement {
    type Intermediate = ();
    type Value = u64;

    fn start(&self) -> Self::Intermediate {}

    fn end(&self, _i: Self::Intermediate) -> Self::Value {
        unreachable!("This measurement uses iter_custom")
    }

    fn add(&self, v1: &Self::Value, v2: &Self::Value) -> Self::Value {
        *v1 + *v2
    }

    fn zero(&self) -> Self::Value {
        0
    }

    fn to_f64(&self, value: &Self::Value) -> f64 {
        *value as f64
    }

    fn formatter(&self) -> &dyn ValueFormatter {
        &MemoryFormatter
    }
}

struct MemoryFormatter;

impl ValueFormatter for MemoryFormatter {
    fn scale_values(&self, typical_value: f64, values: &mut [f64]) -> &'static str {
        let (factor, unitstr) = match typical_value {
            v if v < 0.0 => unreachable!("Negative memory size???"),
            v if v < 1024.0 => (1.0, "B"),
            v if v < 1024.0 * 1024.0 => (1024.0, "KiB"),
            v if v < 1024.0 * 1024.0 * 1024.0 => (1024.0 * 1024.0, "MiB"),
            _ => (1024.0 * 1024.0 * 1024.0, "GiB"),
        };
        values.iter_mut().for_each(|v| *v /= factor);
        unitstr
    }

    fn scale_throughputs(
        &self,
        _typical_value: f64,
        _throughput: &criterion::Throughput,
        _throughputs: &mut [f64],
    ) -> &'static str {
        "B"
    }

    fn scale_for_machines(&self, _values: &mut [f64]) -> &'static str {
        "B"
    }
}

fn test_run_enabled() -> bool {
    env::var_os("TEST_RUN").is_some_and(|v| !v.is_empty())
}

fn color_enabled() -> bool {
    env::var_os("NO_COLOR").is_none()
}

const TEST_RUN_TIMEOUT: Duration = Duration::from_secs(20);

fn log_test_run(name: &str, detail: &str, ok: bool) {
    match (ok, color_enabled()) {
        (true, true) => println!("TEST_RUN {name}: \x1b[1;32mSuccess ({detail})\x1b[0m"),
        (true, false) => println!("TEST_RUN {name}: Success ({detail})"),
        (false, true) => eprintln!("TEST_RUN {name}: \x1b[1;31mFailure: {detail}\x1b[0m"),
        (false, false) => eprintln!("TEST_RUN {name}: Failure: {detail}"),
    }
}

fn test_run_once<F>(name: &str, detail: impl FnOnce(f64) -> String, one_iter: F) -> Result<Vec<f64>>
where
    F: FnOnce() -> Result<f64> + Send,
{
    let (tx, rx) = mpsc::channel();

    thread::scope(|scope| {
        scope.spawn(move || {
            let _ = tx.send(one_iter());
        });

        match rx.recv_timeout(TEST_RUN_TIMEOUT) {
            Ok(Ok(v)) => {
                log_test_run(name, &detail(v), true);
                Ok(vec![v])
            }
            Ok(Err(e)) => {
                log_test_run(name, &format!("{e:#}"), false);
                Err(e)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                kill_tracked_guests();
                log_test_run(
                    name,
                    &format!("timed out after {} seconds", TEST_RUN_TIMEOUT.as_secs()),
                    false,
                );
                // Do not join the benchmark thread: it may still be blocked on I/O, network or a channel.
                std::process::exit(1);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let err = anyhow!("benchmark thread exited without reporting a result");
                log_test_run(name, &format!("{err:#}"), false);
                Err(err)
            }
        }
    })
}

struct IterSample {
    value: f64,
    elapsed: Duration,
}

fn measure_samples<F>(
    name: &str,
    iterations: usize,
    test_detail: impl FnOnce(f64) -> String,
    mut one_iter: F,
) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<IterSample> + Send,
{
    if test_run_enabled() {
        return test_run_once(name, test_detail, || one_iter().map(|s| s.value));
    }

    let mut samples = Vec::with_capacity(iterations);
    let mut criterion = Criterion::default()
        .sample_size(iterations)
        .measurement_time(Duration::from_secs(30))
        .without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let s = one_iter().unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"));
                samples.push(s.value);
                total += s.elapsed;
            }
            total
        });
    });

    Ok(samples)
}

/// Runs a benchmark with Criterion and collects one sample per iteration.
///
/// Each collected sample is the iteration duration in seconds.
pub fn measure_time<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<Duration> + Send,
{
    measure_samples(
        name,
        iterations,
        |v| format!("{v:.6} s"),
        || {
            let d = one_iter()?;
            Ok(IterSample {
                value: d.as_secs_f64(),
                elapsed: d,
            })
        },
    )
}

/// Runs a memory benchmark with Criterion and collects one sample per iteration.
///
/// Each sample is a size in bytes.
pub fn measure_memory<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<u64> + Send,
{
    if test_run_enabled() {
        return test_run_once(
            name,
            |v| format_memory_sample(v as u64),
            || one_iter().map(|v| v as f64),
        );
    }

    let mut samples = Vec::with_capacity(iterations);
    let mut criterion = Criterion::default()
        .with_measurement(MemoryMeasurement)
        .sample_size(iterations)
        .measurement_time(Duration::from_secs(30))
        .without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let mut last = 0u64;
            for _ in 0..iters {
                last = one_iter().unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"));
            }
            samples.push(last as f64);
            last
        });
    });

    Ok(samples)
}

fn format_memory_sample(bytes: u64) -> String {
    let bytes = bytes as f64;
    let (factor, unit) = match bytes {
        v if v < 1024.0 => (1.0, "B"),
        v if v < 1024.0 * 1024.0 => (1024.0, "KiB"),
        v if v < 1024.0 * 1024.0 * 1024.0 => (1024.0 * 1024.0, "MiB"),
        _ => (1024.0 * 1024.0 * 1024.0, "GiB"),
    };
    format!("{:.2} {unit}", bytes / factor)
}

/// Runs a throughput benchmark with Criterion and collects one sample per iteration.
///
/// Each sample is bits per second (`u64`). Criterion output uses [`ThroughputMeasurement`].
pub fn measure_throughput<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<u64> + Send,
{
    if test_run_enabled() {
        return test_run_once(
            name,
            |v| format!("throughput={} bits/s", v as u64),
            || one_iter().map(|v| v as f64),
        );
    }

    let mut samples = Vec::with_capacity(iterations);
    let mut criterion = Criterion::default()
        .with_measurement(ThroughputMeasurement)
        .sample_size(iterations)
        .measurement_time(Duration::from_secs(30))
        .without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = 0u64;
            for _ in 0..iters {
                let value =
                    one_iter().unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"));
                samples.push(value as f64);
                total += value;
            }
            total
        });
    });

    Ok(samples)
}

use std::{env, time::Duration};

use anyhow::Result;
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

fn test_run_enabled() -> bool {
    env::var_os("TEST_RUN").is_some_and(|v| !v.is_empty())
}

fn color_enabled() -> bool {
    env::var_os("NO_COLOR").is_none()
}

fn test_run_once<F>(
    name: &str,
    detail: impl FnOnce(f64) -> String,
    mut one_iter: F,
) -> Option<Result<Vec<f64>>>
where
    F: FnMut() -> Result<f64>,
{
    if !test_run_enabled() {
        return None;
    }

    Some(match one_iter() {
        Ok(v) => {
            if color_enabled() {
                println!("TEST_RUN {name}: \x1b[1;32m========= Success ({}) =========\x1b[0m", detail(v));
            } else {
                println!("TEST_RUN {name}: ========= Success ({}) =========", detail(v));
            }
            Ok(vec![v])
        }
        Err(e) => {
            if color_enabled() {
                eprintln!("TEST_RUN {name}: \x1b[1;31m========= Failure: {e:#} =========\x1b[0m");
            } else {
                eprintln!("TEST_RUN {name}: ========= Failure: {e:#} =========");
            }
            Err(e)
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
    F: FnMut() -> Result<IterSample>,
{
    if let Some(result) = test_run_once(name, test_detail, || one_iter().map(|s| s.value)) {
        return result;
    }

    let mut samples = Vec::with_capacity(iterations);

    let mut criterion = Criterion::default().sample_size(iterations).without_plots();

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
/// # Parameters
///
/// * `name` — label passed to Criterion for this run.
/// * `iterations` — number of samples to collect (`sample_size` for Criterion).
/// * `one_iter` — called once per sample. Must perform a full benchmark iteration
///   (for example spawn a guest, wait for the ready signal, tear down) and return
///   its elapsed time. Returning `Err` aborts the entire benchmark.
///
/// Each collected sample is the iteration duration in seconds.
pub fn measure_time<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<Duration>,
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

/// Runs a benchmark with Criterion and collects one numeric sample per iteration.
///
/// # Parameters
///
/// * `name` — label passed to Criterion for this run.
/// * `iterations` — number of samples to collect (`sample_size` for Criterion).
/// * `one_iter` — called once per sample. Must perform a full benchmark iteration
///   and return the measured value (for example guest RSS in bytes). Returning
///   `Err` aborts the entire benchmark.
///
/// Use this when the sample is not a duration.
pub fn measure_values<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<f64>,
{
    measure_samples(
        name,
        iterations,
        |v| format!("value={v}"),
        || {
            let start = std::time::Instant::now();
            let value = one_iter()?;
            Ok(IterSample {
                value,
                elapsed: start.elapsed(),
            })
        },
    )
}

/// Runs a throughput benchmark with Criterion and collects one sample per iteration.
///
/// Each sample is bits per second (`u64`). Criterion output uses [`ThroughputMeasurement`]
/// so values are formatted as bits/s (not as time).
pub fn measure_throughput<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<u64>,
{
    if let Some(result) = test_run_once(
        name,
        |v| format!("throughput={} bits/s", v as u64),
        || one_iter().map(|v| v as f64),
    ) {
        return result;
    }

    let mut samples = Vec::with_capacity(iterations);

    let mut criterion = Criterion::default()
        .with_measurement(ThroughputMeasurement)
        .sample_size(iterations)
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

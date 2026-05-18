use std::time::Duration;

use anyhow::Result;
use criterion::Criterion;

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
pub fn measure<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<Duration>,
{
    measure_values(name, iterations, || one_iter().map(|d| d.as_secs_f64()))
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
    let mut samples = Vec::with_capacity(iterations);

    let mut criterion = Criterion::default().sample_size(iterations).without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let value =
                    one_iter().unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"));
                samples.push(value);
                total += Duration::from_secs_f64(value);
            }
            total
        });
    });

    Ok(samples)
}

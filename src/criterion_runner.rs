use std::time::Duration;

use anyhow::Result;
use criterion::Criterion;

pub fn measure<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<Duration>,
{
    measure_values(name, iterations, || one_iter().map(|d| d.as_secs_f64()))
}

pub fn measure_values<F>(name: &str, iterations: usize, mut one_iter: F) -> Result<Vec<f64>>
where
    F: FnMut() -> Result<f64>,
{
    let mut samples = Vec::with_capacity(iterations);

    let mut criterion = Criterion::default()
        .sample_size(iterations)
        .without_plots();

    criterion.bench_function(name, |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let value = one_iter()
                    .unwrap_or_else(|e| panic!("benchmark iteration failed: {e:#}"));
                samples.push(value);
                total += Duration::from_secs_f64(value);
            }
            total
        });
    });

    Ok(samples)
}

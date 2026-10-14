use std::fs;
use std::path::Path;

use anyhow::Context;
use chrono::Utc;
use indexmap::IndexMap;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct RunMetadata {
    pub timestamp: String,
    pub iterations: usize,
}

#[derive(Debug, Serialize)]
pub struct BenchmarkResult {
    pub benchmark: String,
    pub platform: String,
    pub unit: String,
    pub samples: Vec<f64>,
    pub mean: f64,
    pub stddev: f64,
    pub run_metadata: RunMetadata,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpus: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p99: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boxplot: Option<BoxplotStats>,
    /// Boot/run phases in seconds, in boot order. Only for traced benchmarks.
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub phases: IndexMap<String, PhaseStats>,
}

/// Samples of one phase, one per iteration.
#[derive(Debug, Serialize)]
pub struct PhaseStats {
    pub samples: Vec<f64>,
    pub mean: f64,
    pub stddev: f64,
}

impl PhaseStats {
    pub fn from_samples(samples: Vec<f64>) -> Self {
        let mean = mean(&samples);
        let stddev = sample_stddev(&samples, mean);
        Self {
            samples,
            mean,
            stddev,
        }
    }
}

/// Summary of a distribution for drawing a boxplot. Whiskers follow Tukey's
/// 1.5·IQR rule, clamped to the observed values.
#[derive(Debug, Serialize)]
pub struct BoxplotStats {
    pub min: f64,
    pub whisker_low: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub whisker_high: f64,
    pub max: f64,
}

impl BoxplotStats {
    /// `sorted` must be non-empty and sorted ascending.
    pub fn from_sorted(sorted: &[f64]) -> Self {
        let q1 = percentile(sorted, 25.0);
        let q3 = percentile(sorted, 75.0);
        let iqr = q3 - q1;
        let low_fence = q1 - 1.5 * iqr;
        let high_fence = q3 + 1.5 * iqr;

        Self {
            min: sorted[0],
            whisker_low: *sorted.iter().find(|&&v| v >= low_fence).unwrap(),
            q1,
            median: percentile(sorted, 50.0),
            q3,
            whisker_high: *sorted.iter().rev().find(|&&v| v <= high_fence).unwrap(),
            max: sorted[sorted.len() - 1],
        }
    }
}

/// Nearest-rank percentile `p` (0..=100) of the non-empty, ascending `sorted`.
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = (p / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// Writes all `results` as a single JSON array to `path`.
pub fn export(results: &[BenchmarkResult], path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("create output directory {}", parent.display()))?;
    }

    let json = serde_json::to_string_pretty(results).context("serialize benchmark results")?;
    fs::write(path, json).with_context(|| format!("write {}", path.display()))?;

    Ok(())
}

impl BenchmarkResult {
    pub fn from_samples(
        benchmark: impl Into<String>,
        platform: impl Into<String>,
        unit: impl Into<String>,
        iterations: usize,
        samples: Vec<f64>,
        concurrency: Option<usize>,
    ) -> Self {
        let mean = mean(&samples);
        let stddev = sample_stddev(&samples, mean);

        Self {
            benchmark: benchmark.into(),
            platform: platform.into(),
            unit: unit.into(),
            samples,
            mean,
            stddev,
            run_metadata: RunMetadata {
                timestamp: Utc::now().to_rfc3339(),
                iterations,
            },
            concurrency,
            memory_mib: None,
            cpus: None,
            p50: None,
            p99: None,
            boxplot: None,
            phases: IndexMap::new(),
        }
    }
}

fn mean(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        0.0
    } else {
        samples.iter().sum::<f64>() / samples.len() as f64
    }
}

fn sample_stddev(samples: &[f64], mean: f64) -> f64 {
    let n = samples.len();
    if n < 2 {
        return 0.0;
    }
    let variance = samples
        .iter()
        .map(|v| {
            let d = v - mean;
            d * d
        })
        .sum::<f64>()
        / (n - 1) as f64;
    variance.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_samples_computes_mean_and_stddev() {
        let r = BenchmarkResult::from_samples(
            "hello",
            "qemu-alma-linux",
            "seconds",
            3,
            vec![1.0, 2.0, 3.0],
            None,
        );
        assert!((r.mean - 2.0).abs() < f64::EPSILON);
        assert!(r.stddev > 0.0);
    }

    #[test]
    fn boxplot_clamps_whiskers_to_data() {
        let mut values: Vec<f64> = (1..=100).map(f64::from).collect();
        values.push(1000.0);
        let b = BoxplotStats::from_sorted(&values);
        assert_eq!(b.min, 1.0);
        assert_eq!(b.q1, 26.0);
        assert_eq!(b.median, 51.0);
        assert_eq!(b.q3, 76.0);
        assert_eq!(b.whisker_low, 1.0);
        assert_eq!(b.whisker_high, 100.0);
        assert_eq!(b.max, 1000.0);
        assert_eq!(percentile(&values, 99.0), 100.0);
    }
}

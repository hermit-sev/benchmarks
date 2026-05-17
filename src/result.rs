use std::fs;
use std::path::Path;

use anyhow::Context;
use chrono::Utc;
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
        let mean = if samples.is_empty() {
            0.0
        } else {
            samples.iter().sum::<f64>() / samples.len() as f64
        };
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
        }
    }

    pub fn export(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("create output directory {}", parent.display()))?;
        }

        let json = serde_json::to_string_pretty(self).context("serialize benchmark result")?;
        fs::write(path, json).with_context(|| format!("write {}", path.display()))?;

        let csv_path = path.with_extension("csv");
        write_tidy_csv(self, &csv_path)?;

        Ok(())
    }

    pub fn default_output_path(
        out_dir: &Path,
        benchmark: &str,
        platform: &str,
        concurrency: Option<usize>,
    ) -> std::path::PathBuf {
        match concurrency {
            Some(n) => out_dir.join(format!("{benchmark}__{platform}__n{n}.json")),
            None => out_dir.join(format!("{benchmark}__{platform}.json")),
        }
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
            "hello_world_roundtrip",
            "qemu-alma-linux",
            "seconds",
            3,
            vec![1.0, 2.0, 3.0],
            None,
        );
        assert!((r.mean - 2.0).abs() < f64::EPSILON);
        assert!(r.stddev > 0.0);
    }
}

fn write_tidy_csv(result: &BenchmarkResult, path: &Path) -> anyhow::Result<()> {
    let mut lines = vec![
        "benchmark,platform,sample_index,value".to_string(),
    ];
    if let Some(n) = result.concurrency {
        lines[0] = "benchmark,platform,concurrency,sample_index,value".to_string();
        for (i, value) in result.samples.iter().enumerate() {
            lines.push(format!(
                "{},{},{},{i},{value}",
                result.benchmark, result.platform, n
            ));
        }
    } else {
        for (i, value) in result.samples.iter().enumerate() {
            lines.push(format!(
                "{},{},{i},{value}",
                result.benchmark, result.platform
            ));
        }
    }
    fs::write(path, lines.join("\n")).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

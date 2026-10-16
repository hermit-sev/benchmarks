use std::process::Command;

use anyhow::{bail, Context, Result};
use indexmap::IndexMap;

use crate::cli::BenchArgs;
use crate::hypervisor::{GuestImage, NetworkConfig, Platform, SpawnOpts};
use crate::result::BenchmarkResult;

use super::{measure_per_boot, HERMIT_IP, TAP_NAME};

const PORT: u16 = 6379;
const CLIENT_BIN: &str = "build/apps/valkey/valkey-benchmark/bin/valkey-benchmark";
const TESTS: &str = "set,get";
const REQUESTS: usize = 100_000;
const PIPELINE: usize = 8;

/// Runs `valkey-benchmark` against a valkey-server guest; one result per test.
pub struct Valkey;

impl Valkey {
    fn slug() -> &'static str {
        "valkey"
    }

    /// Boots a fresh guest for each iteration (one in smoke mode) and measures it once.
    pub fn run(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
        let opts = valkey_spawn_opts(args)?;
        let boots = measure_per_boot(args, &opts, PORT, |_| run_valkey_benchmark(args))?;

        let mut samples: IndexMap<String, Vec<f64>> = IndexMap::new();
        for (test, rps) in boots.iter().flatten() {
            samples.entry(test.clone()).or_default().push(*rps);
        }

        Ok(samples
            .into_iter()
            .map(|(test, samples)| {
                BenchmarkResult::from_samples(
                    format!("{}-{}", Self::slug(), test.to_lowercase()),
                    args.platform.clone(),
                    "requests/s",
                    boots.len(),
                    samples,
                    Some(args.concurrency),
                )
            })
            .collect())
    }
}

#[derive(Debug, serde::Deserialize)]
struct ValkeyBenchmarkRecord {
    test: String,
    rps: f64,
}

/// Returns requests/s per test.
fn run_valkey_benchmark(args: &BenchArgs) -> Result<Vec<(String, f64)>> {
    println!(
        "[valkey] {CLIENT_BIN} -h {HERMIT_IP} -p {PORT} -c {} -n {REQUESTS} -P {PIPELINE} -t {TESTS} --csv",
        args.concurrency
    );
    let output = Command::new(CLIENT_BIN)
        .args(["-h", HERMIT_IP])
        .args(["-p", &PORT.to_string()])
        .args(["-c", &args.concurrency.to_string()])
        .args(["-n", &REQUESTS.to_string()])
        .args(["-P", &PIPELINE.to_string()])
        .args(["-t", TESTS])
        .arg("--csv")
        .output()
        .with_context(|| format!("spawn {CLIENT_BIN}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        bail!(
            "valkey-benchmark failed ({}):\n{stdout}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let results = csv::Reader::from_reader(output.stdout.as_slice())
        .deserialize::<ValkeyBenchmarkRecord>()
        .map(|record| {
            let record =
                record.with_context(|| format!("parse valkey-benchmark csv:\n{stdout}"))?;
            println!("[valkey] {}: {} requests/s", record.test, record.rps);
            Ok((record.test, record.rps))
        })
        .collect::<Result<Vec<_>>>()?;
    if results.is_empty() {
        bail!("no results in valkey-benchmark output:\n{stdout}");
    }

    Ok(results)
}

fn valkey_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let mut opts = args.spawn_opts()?;
    opts.network = Some(NetworkConfig::Tap {
        name: TAP_NAME.to_string(),
    });
    opts.app_folder = None;
    opts.ip_addr = Some(HERMIT_IP.into());

    match (&opts.guest, args.platform()?) {
        (
            GuestImage::HermitImage(_),
            Platform::UhyveHermit
            | Platform::QemuHermit
            | Platform::QemuMicrovmHermit
            | Platform::Firecracker,
        ) => {
            // Hermit lacks IPV6_V6ONLY, so the default `::` listener fails.
            opts.kernel_args = vec![
                "--".into(),
                "--protected-mode".into(),
                "no".into(),
                "--bind".into(),
                "0.0.0.0".into(),
            ];
        }
        (GuestImage::HermitImage(_), _) => {
            bail!("valkey on {} is unsupported for Hermit", args.platform)
        }
        // The systemd unit in the image starts valkey and configures eth0 from ARG1.
        (GuestImage::LinuxImage { .. }, _) => {
            opts.kernel_args.clear();
        }
        (GuestImage::KernelAndInitrd { .. }, _) => {
            opts.kernel_args = vec![
                "/valkey-root/bin/valkey-server".into(),
                "--protected-mode".into(),
                "no".into(),
            ];
        }
        other => bail!("unsupported configuration {other:?}"),
    }

    Ok(opts)
}

use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crate::cli::BenchArgs;
use crate::hypervisor::{from_platform, GuestImage, NetworkConfig, Platform, SpawnOpts};
use crate::result::BenchmarkResult;

use super::{connect_retry_timeout, HERMIT_IP, TAP_NAME};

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

    pub fn run(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
        let platform = args.platform()?;
        let opts = valkey_spawn_opts(args)?;
        let backend = from_platform(platform, &opts)?;

        let spawned = backend.spawn_guest(&opts)?;
        let addr = format!("{HERMIT_IP}:{PORT}");
        // Alma guests boot systemd before valkey comes up, so allow up to a minute.
        let result = connect_retry_timeout(&addr, Duration::from_secs(5), 12)
            .and_then(|_| run_valkey_benchmark(args));
        spawned.vm.kill()?;

        result
    }
}

#[derive(Debug, serde::Deserialize)]
struct ValkeyBenchmarkRecord {
    test: String,
    rps: f64,
}

fn run_valkey_benchmark(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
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
            Ok(BenchmarkResult::from_samples(
                format!("{}-{}", Valkey::slug(), record.test.to_lowercase()),
                args.platform.clone(),
                "requests/s",
                1,
                vec![record.rps],
                Some(args.concurrency),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    if results.is_empty() {
        bail!("no results in valkey-benchmark output:\n{stdout}");
    }

    Ok(results)
}

fn valkey_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let mut opts = args.spawn_opts(Some(2 * 1024))?;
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

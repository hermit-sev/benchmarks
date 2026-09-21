use anyhow::{bail, Result};
use std::io::{BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;
use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::{from_platform, NetworkConfig, Platform, SpawnOpts};
use crate::result::BenchmarkResult;

use super::{connect_retry_timeout, Benchmark};

pub struct Valkey;

use super::TAP_NAME;

const BENCH_PORT: u16 = 6379;

/// Command used to shutdown the valkey server
///
/// See [https://valkey.io/topics/protocol/] for encoding info and [https://redis.io/docs/latest/commands/shutdown/] for command parameters
const SHUTDOWN_SEQUENCE: &[u8] = b"*3\r\n$8\r\nshutdown\r\n$6\r\nnosave\r\n$5\r\nforce\r\n";

impl Valkey {
    fn slug() -> &'static str {
        "valkey"
    }

    fn run(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
        let platform = args.platform()?;
        let opts = valkey_spawn_opts(args)?;
        let backend = from_platform(platform, &opts)?;

        let mut spawned = backend.spawn_guest(&opts)?;

        wait_for_server()?;
        let results = valkey_bench_start(args)?;
        shutdown_server()?;

        let _ = spawned.vm.wait()?;

        Ok(results)
    }
}

#[derive(Debug, serde::Deserialize)]
struct ValkeyBenchmarkRecord {
    test: String,
    avg_latency_ms: String,
}

fn wait_for_server() -> Result<()> {
    let _ = connect_retry_timeout("127.0.0.1:6379", Duration::from_secs(5), 6)?;
    Ok(())
}

fn shutdown_server() -> Result<()> {
    let mut conn = connect_retry_timeout("127.0.0.1:6379", Duration::from_secs(5), 6)?;
    conn.write(SHUTDOWN_SEQUENCE)?;
    Ok(())
}

fn valkey_bench_start(args: &BenchArgs) -> Result<Vec<BenchmarkResult>> {
    let binary = args
        .app_folder_host
        .clone()
        .expect("no path provided for valkey-benchmark binary")
        .join("valkey-benchmark");

    let mut cmd = Command::new(&binary);
    cmd.arg("-c").arg(args.concurrency.to_string());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let child = cmd.spawn()?;
    let result = child.wait_with_output()?;

    let mut reader = csv::Reader::from_reader(BufReader::new(result.stdout.as_slice()));

    let results = reader
        .deserialize::<ValkeyBenchmarkRecord>()
        .into_iter()
        .map(|result| {
            result
                .map(|record| {
                    BenchmarkResult::from_samples(
                        record.test,
                        args.platform.clone(),
                        "ms",
                        1,
                        vec![record.avg_latency_ms.parse().unwrap()],
                        if args.concurrency > 1 {
                            Some(args.concurrency)
                        } else {
                            None
                        },
                    )
                })
                .map_err(|v| v.into())
        })
        .collect::<Result<Vec<BenchmarkResult>>>();

    results
}

fn valkey_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let platform = args.platform()?;
    let mut opts = args.spawn_opts()?;
    opts.memory_mb = 2048;
    opts.network = Some(NetworkConfig::Tap {
        name: TAP_NAME.to_string(),
    });
    opts.capture_guest_output = true;
    opts.capture_guest_output = true;

    match platform {
        Platform::UhyveHermit | Platform::QemuHermit | Platform::QemuMicrovmHermit => {
            opts.kernel_args = hermit_args();
        }
        Platform::UhyveSnapshotHermit => {
            opts.kernel_args = hermit_args();
            opts.guest_env.push("HERMIT_SNAPSHOT=1".into());
        }
        Platform::CloudHypervisor | Platform::Firecracker if args.platform.contains("hermit") => {
            bail!(
                "python on firecracker/cloud-hypervisor Hermit is unsupported; \
                 use uhyve-hermit, qemu-hermit, or firecracker-linux-minimal"
            );
        }
        Platform::QemuMinimalLinux
        | Platform::QemuMicrovmMinimalLinux
        | Platform::Firecracker
        | Platform::CloudHypervisor => {
            if matches!(
                platform,
                Platform::QemuMinimalLinux | Platform::QemuMicrovmMinimalLinux
            ) || args.platform.contains("minimal")
            {
                opts.kernel_args = minimal_kernel_args();
            } else {
                opts.kernel_args.clear();
            }
            opts.app_folder = None;
        }
        Platform::QemuDiskLinux | Platform::LibkrunAlmaLinux | Platform::QemuMicrovmDiskLinux => {
            opts.kernel_args.clear();
            opts.app_folder = None;
        }
    }

    Ok(opts)
}

fn hermit_args() -> Vec<String> {
    vec!["--".into(), "--protected-mode".into(), "no".into()]
}

fn minimal_kernel_args() -> Vec<String> {
    vec![
        "/valkey-root/bin/valkey-server".into(),
        "--protected-mode".into(),
        "no".into(),
    ]
}

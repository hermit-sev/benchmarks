use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crate::cli::BenchArgs;
use crate::hypervisor::{
    from_platform, AppFolderMount, GuestImage, NetworkConfig, Platform, SpawnOpts,
};
use crate::result::BenchmarkResult;

use super::{connect_retry_timeout, Benchmark, HERMIT_IP, TAP_NAME};

const PORT: u16 = 9975;
const WRK_CONNECTIONS: usize = 100;
const WRK_DURATION: &str = "10s";
const WRK_WARMUP_DURATION: &str = "3s";

/// Serves `test100.html`.
pub struct Lighttpd100;
impl Benchmark for Lighttpd100 {
    fn slug() -> &'static str {
        "lighttpd-100"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        run_lighttpd::<Self>(args, "100")
    }
}

/// Serves `test10k.html`.
pub struct Lighttpd10k;
impl Benchmark for Lighttpd10k {
    fn slug() -> &'static str {
        "lighttpd-10k"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        run_lighttpd::<Self>(args, "10k")
    }
}

fn run_lighttpd<B: Benchmark>(args: &BenchArgs, size: &str) -> Result<BenchmarkResult> {
    let platform = args.platform()?;
    let opts = lighttpd_spawn_opts(args)?;
    let backend = from_platform(platform, &opts)?;

    let spawned = backend.spawn_guest(&opts)?;
    let addr = format!("{HERMIT_IP}:{PORT}");
    // Alma guests boot systemd before lighttpd comes up, so allow up to a minute.
    let result = connect_retry_timeout(&addr, Duration::from_secs(5), 12)
        .and_then(|_| run_wrk::<B>(args, &addr, size));
    spawned.vm.kill()?;

    result
}

fn run_wrk<B: Benchmark>(args: &BenchArgs, addr: &str, size: &str) -> Result<BenchmarkResult> {
    let url = format!("http://{addr}/test{size}.html");
    // warmup
    wrk(&url, args.concurrency, WRK_WARMUP_DURATION)?;
    // real run
    let requests_per_sec = wrk(&url, args.concurrency, WRK_DURATION)?;
    println!("[lighttpd] {requests_per_sec} requests/s");

    Ok(B::into_result(
        args.platform.clone(),
        "requests/s",
        1,
        vec![requests_per_sec],
        Some(args.concurrency),
    ))
}

/// Runs wrk against `url` and returns the measured requests/s.
fn wrk(url: &str, threads: usize, duration: &str) -> Result<f64> {
    println!("[lighttpd] wrk -c{WRK_CONNECTIONS} -d{duration} -t {threads} {url}");
    let output = Command::new("wrk")
        .arg(format!("-c{WRK_CONNECTIONS}"))
        .arg(format!("-d{duration}"))
        .arg("-t")
        .arg(threads.to_string())
        .arg(url)
        .output()
        .context("spawn wrk")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        bail!(
            "wrk failed ({}):\n{stdout}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    // println!("{stdout}");

    Ok(stdout
        .lines()
        .find_map(|line| line.strip_prefix("Requests/sec:"))
        .with_context(|| format!("no Requests/sec in wrk output:\n{stdout}"))?
        .trim()
        .parse::<f64>()?)
}

fn lighttpd_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let mut opts = args.spawn_opts(Some(256))?;
    opts.network = Some(NetworkConfig::Tap {
        name: TAP_NAME.to_string(),
    });

    match (&opts.guest, args.platform()?) {
        (GuestImage::HermitImage(_), Platform::UhyveHermit | Platform::QemuHermit) => {
            let host_dir = args
                .app_folder_host
                .clone()
                .context("--app-folder-host (lighttpd root tree) is required")?;
            opts.app_folder = Some(AppFolderMount {
                host_dir,
                guest_dir: "/lighttpd-root".into(),
                virtiofs_tag: Some("lighttpd-root".into()),
            });
            opts.ip_addr = Some(HERMIT_IP.into());
            opts.kernel_args = vec![
                "--".into(),
                "-D".into(),
                "-f".into(),
                "/lighttpd-root/lighttpd.conf".into(),
            ];
        }
        (GuestImage::HermitImage(_), _) => bail!(
            "lighttpd on {} is unsupported (needs virtio-fs and a non-PVH image); \
             use uhyve-hermit or qemu-hermit",
            args.platform
        ),
        // The systemd unit in the image starts lighttpd and configures eth0 from ARG1.
        (GuestImage::LinuxImage { .. }, _) => {
            if args.memory_mib.is_none() {
                // Override memory only if not overwritten by user
                opts.memory_mb = 1024;
            }
            opts.app_folder = None;
            opts.ip_addr = Some(HERMIT_IP.into());
            opts.kernel_args.clear();
        }
        (GuestImage::KernelAndInitrd { .. }, _) => {
            opts.app_folder = None;
            opts.ip_addr = Some(HERMIT_IP.into());
            opts.kernel_args = vec![
                "/lighttpd-root/bin/lighttpd".into(),
                "-D".into(),
                "-f".into(),
                "/lighttpd-root/lighttpd.conf".into(),
            ];
        }
        other => bail!("lighttpd: unsupported image/platform {other:?}"),
    }

    Ok(opts)
}

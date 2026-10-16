use std::io::Read;
use std::sync::{Arc, Barrier, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::{from_platform, HypervisorBackend, NetworkConfig, SpawnOpts};
use crate::result::BenchmarkResult;

use super::Benchmark;

/// Host-side gateway on the TAP bridge (`bridge0`).
const HERMIT_GATEWAY: &str = "10.0.5.2";
const TAP_NAME: &str = "tap10";
const BOOT_PORT_BASE: u16 = 9976;
const IP_PREFIX: &str = "10.0.5";
const FIRST_GUEST_IP_OCTET: u8 = 3;
const LAST_GUEST_IP_OCTET: u8 = 254;
const MAX_STALL_RETRIES: usize = 3;

pub struct NwBoot;

impl Benchmark for NwBoot {
    fn slug() -> &'static str {
        "nw-boot"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            anyhow::bail!("nw-boot only supports --concurrency 1");
        }

        let platform = args.platform()?;
        let mut opts = nw_boot_spawn_opts(args, ["--"].iter().map(|s| s.to_string()).collect())?;
        opts.network = Some(NetworkConfig::Tap {
            name: TAP_NAME.to_string(),
        });

        let backend = from_platform(platform, &opts)?;
        let name = format!(
            "{}__m{}M",
            Self::criterion_name(&args.platform, None),
            opts.memory_mb
        );

        // Give each iteration a distinct guest IP  to avoid cross-iteration interference
        let mut ip_octet = FIRST_GUEST_IP_OCTET;
        let mut port = BOOT_PORT_BASE;
        let mut prev: Option<Duration> = None;
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            let mut attempt = 0;
            loop {
                let mut iter_opts = opts.clone();
                iter_opts.ip_addr = Some(format!("{IP_PREFIX}.{ip_octet}"));
                ip_octet = if ip_octet == LAST_GUEST_IP_OCTET {
                    FIRST_GUEST_IP_OCTET
                } else {
                    ip_octet + 1
                };

                // Give each iteration a distinct TCP port to avoid delays from port reuse/TIME_WAIT.
                let iter_port = port;
                port = port.checked_add(1).unwrap_or(BOOT_PORT_BASE);
                iter_opts.kernel_args = vec![
                    "--".to_string(),
                    format!("dest={HERMIT_GATEWAY}:{iter_port}"),
                ];

                let elapsed =
                    measure_time_to_first_packet(backend.as_ref(), &iter_opts, iter_port)?;
                attempt += 1;
                if attempt <= MAX_STALL_RETRIES && prev.is_some_and(|p| is_stall(p, elapsed)) {
                    eprintln!(
                        "nw-boot: discarding {:.3} s sample (previous {:.3} s), retrying",
                        elapsed.as_secs_f64(),
                        prev.unwrap().as_secs_f64()
                    );
                    continue;
                }
                prev = Some(elapsed);
                return Ok(elapsed);
            }
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "s",
            args.iterations,
            samples,
            None,
        ))
    }
}

/// A sample counts as a stall if it is more than 5x the previous sample and
/// roughly 1 s slower than it.
fn is_stall(prev: Duration, sample: Duration) -> bool {
    let diff = sample.saturating_sub(prev);
    sample > prev * 5 && diff > Duration::from_millis(900) && diff < Duration::from_millis(1100)
}

fn nw_boot_spawn_opts(args: &BenchArgs, kernel_args: Vec<String>) -> Result<SpawnOpts> {
    let mut opts = args.spawn_opts()?;
    opts.kernel_args = kernel_args;
    opts.capture_guest_output = false;
    Ok(opts)
}

fn measure_time_to_first_packet(
    backend: &dyn HypervisorBackend,
    opts: &SpawnOpts,
    port: u16,
) -> Result<Duration> {
    // Pause between iterations to avoid network hickups.
    thread::sleep(Duration::from_millis(100));
    let bind_addr = format!("{HERMIT_GATEWAY}:{port}");

    let (tx, rx) = std::sync::mpsc::channel::<Duration>();
    let listener = std::net::TcpListener::bind(&bind_addr)
        .with_context(|| format!("bind TCP listener on {bind_addr}"))?;
    listener
        .set_nonblocking(false)
        .context("configure TCP listener")?;

    let start = Arc::new(OnceLock::<Instant>::new());
    let ready = Arc::new(Barrier::new(2));

    let host_start = Arc::clone(&start);
    let host_ready = Arc::clone(&ready);
    let host = thread::spawn(move || -> Result<()> {
        host_ready.wait();
        let (mut stream, _peer) = listener.accept().context("accept guest connection")?;
        let mut buf = [0u8; 1];
        stream
            .read_exact(&mut buf)
            .context("read first byte from guest")?;
        let start = host_start
            .get()
            .copied()
            .context("start timestamp not set")?;
        tx.send(start.elapsed())
            .map_err(|_| anyhow::anyhow!("timing channel closed"))?;
        Ok(())
    });

    // Wait until the listener thread is ready to accept connections, then
    // start timing and spawn the hypervisor/guest.
    ready.wait();

    let spawned = backend.spawn_guest(opts)?;
    let _ = start.set(spawned.vmm_spawn_start);

    let elapsed = rx
        .recv_timeout(Duration::from_secs(30))
        .context("timeout waiting for first packet")?;

    spawned.vm.wait()?;

    host.join()
        .map_err(|_| anyhow::anyhow!("host listener thread panicked"))??;

    Ok(elapsed)
}

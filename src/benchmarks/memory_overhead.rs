use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::result::BenchmarkResult;

use super::Benchmark;

const POLL_INTERVAL: Duration = Duration::from_millis(100);

pub struct MemoryOverhead;

impl Benchmark for MemoryOverhead {
    fn slug() -> &'static str {
        "memory_overhead"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        let concurrency = args.concurrency;
        let backend = args.backend()?;
        let opts = args.spawn_opts(None)?;

        let name = Self::criterion_name(&args.platform, Some(concurrency));
        let samples = criterion_runner::measure_memory(&name, args.iterations, || {
            one_iteration(backend.as_ref(), &opts, concurrency)
                .with_context(|| format!("spawn {concurrency} instance(s)"))
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "bytes",
            args.iterations,
            samples,
            Some(concurrency),
        ))
    }
}

fn one_iteration(
    backend: &dyn crate::hypervisor::HypervisorBackend,
    opts: &crate::hypervisor::SpawnOpts,
    concurrency: usize,
) -> Result<u64> {
    let baseline = memory_current_bytes()?;

    let mut batch = backend
        .spawn_guests(opts, concurrency)
        .context("spawn instances")?;

    let mut peak = baseline;
    loop {
        peak = peak.max(memory_current_bytes()?);
        if !batch.is_any_running()? {
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }

    batch.wait_all().context("wait for instance completion")?;

    Ok(peak.saturating_sub(baseline))
}

/// Resident memory attributed to this process's cgroup (bytes).
fn memory_current_bytes() -> Result<u64> {
    let dir = cgroup_dir()?;
    ensure_dedicated_scope(&dir)?;
    read_memory_current(&dir)
}

fn cgroup_dir() -> Result<PathBuf> {
    let content = fs::read_to_string("/proc/self/cgroup").context("read /proc/self/cgroup")?;
    for line in content.lines() {
        if let Some(path) = line.strip_prefix("0::") {
            let path = path.trim();
            if path.is_empty() {
                bail!(
                    "process is in the cgroup v2 root; needs to run inside a systemd scope!"
                );
            }
            return Ok(PathBuf::from("/sys/fs/cgroup").join(path.trim_start_matches('/')));
        }
    }
    bail!("no cgroup v2 hierarchy entry in /proc/self/cgroup")
}

/// Reject session-wide cgroups where unrelated processes would pollute the measurement.
fn ensure_dedicated_scope(cgroup_dir: &Path) -> Result<()> {
    let name = cgroup_dir
        .file_name()
        .and_then(|s| s.to_str())
        .with_context(|| format!("invalid cgroup path {}", cgroup_dir.display()))?;

    if name.starts_with("run-") && name.ends_with(".scope") {
        return Ok(());
    }

    bail!(
        "memory-overhead must run in a dedicated systemd scope, not `{name}`; \
         use `make bench-memory-overhead-…` or wrap with: \
         systemd-run --user --scope -p MemoryAccounting=yes -- …"
    )
}

fn read_memory_current(cgroup_dir: &Path) -> Result<u64> {
    let path = cgroup_dir.join("memory.current");
    let raw = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    raw.trim()
        .parse()
        .with_context(|| format!("parse memory.current: {raw:?}"))
}

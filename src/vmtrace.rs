//! Boot and run phases of VMs, traced on the host with bpftrace
//! (`scripts/vm-timeline.bt`).
//!
//! Start a [`VmTracer`] before spawning the VMs, record a [`TracedRun`] per VM and call
//! [`VmTracer::finish`] after the last one exited.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{anyhow, bail, ensure, Context, Result};
use indexmap::IndexMap;

use crate::result::PhaseStats;

const SCRIPT: &str = include_str!("../scripts/vm-timeline.bt");
const ATTACH_TIMEOUT: Duration = Duration::from_secs(60);

/// Timing markers written by the guests to port 0xe9.
mod marker {
    pub const LINUX_START_KERNEL: u8 = 0x20;
    pub const LINUX_RUN_INIT: u8 = 0x21;
    pub const SHIM_APP_START: u8 = 0x30;
    pub const SHIM_APP_END: u8 = 0x31;
    pub const HERMIT_KERNEL: u8 = 0x40;
    pub const HERMIT_APP_START: u8 = 0x41;
}

/// `CLOCK_MONOTONIC` in nanoseconds, the clock of bpftrace's `nsecs`.
pub fn monotonic_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

#[derive(Debug, Clone, Copy)]
enum EventKind {
    Exec,
    CreateVm,
    Entry,
    Marker(u8),
    Serial,
    UhyveEvent,
    Exit,
}

#[derive(Debug, Clone, Copy)]
struct Event {
    ns: u64,
    kind: EventKind,
}

/// One VM run, as seen by the harness.
pub struct TracedRun {
    /// PID of the VMM process.
    pub pid: u32,
    /// [`SpawnResult::vmm_spawn_ns`](crate::hypervisor::SpawnResult::vmm_spawn_ns).
    pub spawn_ns: u64,
    /// [`monotonic_ns`] right after the VMM was reaped.
    pub wait_end_ns: u64,
}

impl TracedRun {
    /// Call right after the VMM was reaped. `pid` is `None` for in-process VMMs, which
    /// can't be traced.
    pub fn new(pid: Option<u32>, spawn_ns: u64) -> Result<Self> {
        let wait_end_ns = monotonic_ns();
        Ok(Self {
            pid: pid.context("in-process VMMs can't be traced")?,
            spawn_ns,
            wait_end_ns,
        })
    }
}

/// A running bpftrace tracing all VMMs spawned by this process.
pub struct VmTracer {
    child: Child,
    events: JoinHandle<HashMap<u32, Vec<Event>>>,
}

impl VmTracer {
    /// Starts bpftrace through `sudo -n` and waits until its probes are attached.
    pub fn start() -> Result<Self> {
        let mut child = Command::new("sudo")
            .args(["-n", "bpftrace", "-B", "line", "-e", SCRIPT])
            .arg(std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("start bpftrace")?;

        // bpftrace announces "Attached N probes" on stdout or stderr, depending on its version.
        let (ready_tx, ready_rx) = mpsc::channel();
        let stderr = child.stderr.take().unwrap();
        let stderr_ready = ready_tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if line.starts_with("Attached") {
                    let _ = stderr_ready.send(());
                } else {
                    eprintln!("bpftrace: {line}");
                }
            }
        });
        let stdout = child.stdout.take().unwrap();
        let events = thread::spawn(move || {
            let mut events: HashMap<u32, Vec<Event>> = HashMap::new();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.starts_with("Attached") {
                    let _ = ready_tx.send(());
                    continue;
                }
                match parse_line(&line) {
                    Some((pid, event)) => events.entry(pid).or_default().push(event),
                    None if line.trim().is_empty() => {}
                    None => eprintln!("bpftrace: unexpected output `{line}`"),
                }
            }
            events
        });

        if ready_rx.recv_timeout(ATTACH_TIMEOUT).is_err() {
            let _ = child.kill();
            bail!("bpftrace did not attach its probes (does `sudo -n bpftrace` work?)");
        }
        Ok(Self { child, events })
    }

    /// Stops bpftrace and computes the phases of `runs`, one sample per run and phase.
    pub fn finish(mut self, runs: &[TracedRun]) -> Result<IndexMap<String, PhaseStats>> {
        // sudo relays SIGINT to bpftrace, which then prints the remaining events and exits.
        // SAFETY: kill(2) has no memory-safety preconditions.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGINT) };
        self.child.wait().context("wait for bpftrace")?;
        let events = self
            .events
            .join()
            .map_err(|_| anyhow!("bpftrace reader panicked"))?;

        let mut samples: IndexMap<String, Vec<f64>> = IndexMap::new();
        for (i, run) in runs.iter().enumerate() {
            let run_events = events.get(&run.pid).map(Vec::as_slice).unwrap_or_default();
            let phases = phases(run_events, run.spawn_ns, run.wait_end_ns)
                .with_context(|| format!("phases of run {i} (pid {})", run.pid))?;
            if i > 0 {
                ensure!(
                    phases.keys().eq(samples.keys()),
                    "run {i} (pid {}) has phases {:?}, earlier runs {:?}",
                    run.pid,
                    phases.keys().collect::<Vec<_>>(),
                    samples.keys().collect::<Vec<_>>()
                );
            }
            for (name, seconds) in phases {
                samples.entry(name.to_string()).or_default().push(seconds);
            }
        }
        Ok(samples
            .into_iter()
            .map(|(name, samples)| (name, PhaseStats::from_samples(samples)))
            .collect())
    }
}

/// Parses `<ns> <pid> <event> [args]`.
fn parse_line(line: &str) -> Option<(u32, Event)> {
    let mut fields = line.split_whitespace();
    let ns = fields.next()?.parse().ok()?;
    let pid = fields.next()?.parse().ok()?;
    let hex = |field: Option<&str>| u64::from_str_radix(field?.strip_prefix("0x")?, 16).ok();
    let kind = match fields.next()? {
        "exec" => EventKind::Exec,
        "create_vm" => EventKind::CreateVm,
        "entry" => EventKind::Entry,
        "marker" => EventKind::Marker(hex(fields.next())? as u8),
        "serial" => EventKind::Serial,
        "event" => EventKind::UhyveEvent,
        "exit" => EventKind::Exit,
        _ => return None,
    };
    Some((pid, Event { ns, kind }))
}

/// Phase durations in seconds of one VMM, in boot order. Phases that don't exist on the
/// platform (e.g. `guest_shutdown` without an application end marker) are left out.
///
/// Guest markers are taken at their last occurrence: the firmware's debug output on the
/// same port can contain any value, but only before the kernel starts.
fn phases(
    events: &[Event],
    spawn_ns: u64,
    wait_end_ns: u64,
) -> Result<IndexMap<&'static str, f64>> {
    let first = |pred: fn(&EventKind) -> bool| events.iter().find(|e| pred(&e.kind)).map(|e| e.ns);
    let last_marker = |codes: &[u8]| {
        events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Marker(m) if codes.contains(&m)))
            .map(|e| e.ns)
            .max()
    };

    let entry = first(|k| matches!(k, EventKind::Entry)).context("no kvm_entry")?;
    let kernel = last_marker(&[marker::LINUX_START_KERNEL, marker::HERMIT_KERNEL])
        .context("no kernel start marker")?;
    let app_start = last_marker(&[
        marker::LINUX_RUN_INIT,
        marker::SHIM_APP_START,
        marker::HERMIT_APP_START,
    ])
    .context("no application start marker")?;
    let exit = first(|k| matches!(k, EventKind::Exit)).context("no VMM exit")?;
    let app_end = last_marker(&[marker::SHIM_APP_END]);

    // VMM setup and SEV launch interleave differently per VMM, so they are one phase.
    let mut boundaries = vec![
        ("vmm_startup", spawn_ns),
        ("pre_kernel", entry),
        ("kernel_boot", kernel),
        ("application", app_start),
    ];
    if let Some(app_end) = app_end {
        boundaries.push(("guest_shutdown", app_end));
    }
    boundaries.extend([("teardown", exit), ("", wait_end_ns)]);

    let mut phases = IndexMap::new();
    for pair in boundaries.windows(2) {
        let ((name, start), (_, end)) = (pair[0], pair[1]);
        ensure!(end >= start, "`{name}` ends before it starts");
        phases.insert(name, (end - start) as f64 / 1e9);
    }
    Ok(phases)
}

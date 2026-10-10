//! Executes runs, each as a `hyperbench exec <run-id>` child process in its own process
//! group.

use std::fmt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};
use std::{env, thread};

use anyhow::{anyhow, bail, Context, Result};

use crate::cli;
use crate::config::Config;
use crate::matrix::{Entry, Invocation};

const POLL_INTERVAL: Duration = Duration::from_millis(100);
const TAP_SCRIPT: &str = "scripts/create_tap.sh";

/// Process group of the running child, 0 if there is none.
static CHILD_PGID: AtomicI32 = AtomicI32::new(0);

pub enum Outcome {
    Ok,
    Failed(ExitStatus),
    TimedOut(Duration),
    Error(anyhow::Error),
}

impl Outcome {
    pub fn is_ok(&self) -> bool {
        matches!(self, Outcome::Ok)
    }
}

/// The alternate form (`{:#}`) adds ANSI colors.
impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const GREEN: &str = "\x1b[32m";
        const RED: &str = "\x1b[31m";
        const RESET: &str = "\x1b[0m";

        let (color, text) = match self {
            Outcome::Ok => (GREEN, "ok".to_string()),
            Outcome::Failed(status) => (RED, format!("failed ({status})")),
            Outcome::TimedOut(timeout) => (RED, format!("timed out after {}s", timeout.as_secs())),
            Outcome::Error(error) => (RED, format!("error: {error:#}")),
        };
        if f.alternate() {
            write!(f, "{color}{text}{RESET}")
        } else {
            f.write_str(&text)
        }
    }
}

/// Executes `entries` one after another and returns their outcomes. A failing run
/// doesn't stop the others.
pub fn run_all(config: &Config, entries: &[Entry]) -> Result<Vec<Outcome>> {
    install_signal_handlers();
    let exe = env::current_exe().context("locate the hyperbench binary")?;
    if entries
        .iter()
        .any(|e| config.benchmarks[e.benchmark].network)
    {
        ensure_tap_device(config)?;
    }

    let mut outcomes = Vec::new();
    for entry in entries {
        println!("=== {} ===", entry.id);
        let outcome = match entry.invocation(config) {
            Ok(invocation) => run_one(config, &exe, &entry.id, &invocation),
            Err(error) => Outcome::Error(error),
        };
        println!("=== {}: {outcome} ===", entry.id);
        outcomes.push(outcome);
    }
    Ok(outcomes)
}

fn run_one(config: &Config, exe: &Path, id: &str, invocation: &Invocation) -> Outcome {
    let mut command = match invocation.run_prefix.split_first() {
        Some((program, args)) => {
            let mut command = Command::new(program);
            command.args(args).arg(exe);
            command
        }
        None => Command::new(exe),
    };
    // Guests must not touch the terminal: as a background process group they'd be stopped.
    command
        .args(["exec", id])
        .args(cli::verbose().then_some("--verbose"))
        .args(cli::smoke().then_some("--smoke"))
        .current_dir(&config.root)
        .stdin(Stdio::null())
        .process_group(0);

    let timeout =
        Duration::from_secs_f64(invocation.timeout as f64 * config.machine.timeout_multiplier);
    let outcome = match command.spawn() {
        Ok(child) => wait(child, timeout),
        Err(error) => Outcome::Error(anyhow!(error).context("start run")),
    };

    if let Some((program, args)) = invocation.post_run.split_first() {
        let status = Command::new(program)
            .args(args)
            .current_dir(&config.root)
            .status();
        match status {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("warning: post-run command failed ({status})"),
            Err(error) => eprintln!("warning: post-run command: {error}"),
        }
    }
    outcome
}

/// Waits for `child`, killing its process group once `timeout` has passed.
fn wait(mut child: Child, timeout: Duration) -> Outcome {
    let pgid = child.id() as i32;
    CHILD_PGID.store(pgid, Ordering::SeqCst);
    let deadline = Instant::now() + timeout;
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Outcome::Ok,
            Ok(Some(status)) => break Outcome::Failed(status),
            Ok(None) if Instant::now() >= deadline => {
                kill_group(pgid);
                let _ = child.wait();
                break Outcome::TimedOut(timeout);
            }
            Ok(None) => thread::sleep(POLL_INTERVAL),
            Err(error) => break Outcome::Error(anyhow!(error).context("wait for run")),
        }
    };
    CHILD_PGID.store(0, Ordering::SeqCst);
    outcome
}

fn kill_group(pgid: i32) {
    // SAFETY: kill(2) has no memory-safety preconditions.
    unsafe { libc::kill(-pgid, libc::SIGKILL) };
}

/// Kills the running child's process group when the runner itself is interrupted.
fn install_signal_handlers() {
    extern "C" fn on_signal(signal: libc::c_int) {
        let pgid = CHILD_PGID.load(Ordering::SeqCst);
        if pgid != 0 {
            kill_group(pgid);
        }
        // SAFETY: _exit(2) is async-signal-safe.
        unsafe { libc::_exit(128 + signal) };
    }
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only calls async-signal-safe functions.
        unsafe { libc::signal(signal, on_signal as *const () as libc::sighandler_t) };
    }
}

/// Creates the tap devices with `scripts/create_tap.sh` if the configured one is missing.
fn ensure_tap_device(config: &Config) -> Result<()> {
    let device = &config.machine.network.device;
    if Path::new("/sys/class/net").join(device).exists() {
        return Ok(());
    }
    println!("tap device {device} not found, creating it with {TAP_SCRIPT}");
    let mut command = if config.machine.sudo {
        let mut command = Command::new("sudo");
        command.arg(TAP_SCRIPT);
        command
    } else {
        Command::new(TAP_SCRIPT)
    };
    let status = command
        .current_dir(&config.root)
        .status()
        .with_context(|| format!("run {TAP_SCRIPT}"))?;
    if !status.success() {
        bail!("{TAP_SCRIPT} failed ({status})");
    }
    Ok(())
}

mod cloud_hypervisor;
mod firecracker;
mod libkrun;
mod qemu;
mod uhyve;
mod uhyve_snapshot;
mod virtiofsd;

use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Instant;

use anyhow::{bail, Context, Result};

static TRACKED_GUEST_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn track_guest_pid(pid: u32) {
    TRACKED_GUEST_PIDS
        .lock()
        .expect("TRACKED_GUEST_PIDS poisoned")
        .push(pid);
}

fn untrack_guest_pid(pid: u32) {
    TRACKED_GUEST_PIDS
        .lock()
        .expect("TRACKED_GUEST_PIDS poisoned")
        .retain(|p| *p != pid);
}

/// Send SIGKILL to every guest PID still tracked (TEST_RUN timeout cleanup).
pub fn kill_tracked_guests() {
    let pids = std::mem::take(
        &mut *TRACKED_GUEST_PIDS
            .lock()
            .expect("TRACKED_GUEST_PIDS poisoned"),
    );
    for pid in pids {
        let _ = kill_pid(pid);
    }
}

fn kill_pid(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .with_context(|| format!("kill -9 {pid}"))?;
    if !status.success() {
        bail!("kill -9 {pid} exited with {status}");
    }
    Ok(())
}

pub use qemu::{QemuBackend, QemuMicrovmBackend, QemuProfile};
pub use uhyve::UhyveBackend;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    UhyveHermit,
    UhyveSnapshotHermit,
    QemuHermit,
    QemuDiskLinux,
    QemuMicrovmDiskLinux,
    QemuMinimalLinux,
    QemuMicrovmHermit,
    QemuMicrovmMinimalLinux,
    Firecracker,
    CloudHypervisor,
    LibkrunAlmaLinux,
}

impl Platform {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "uhyve-hermit" => Ok(Self::UhyveHermit),
            "uhyve-snapshot-hermit" => Ok(Self::UhyveSnapshotHermit),
            "qemu-hermit" => Ok(Self::QemuHermit),
            "qemu-disk-linux" => Ok(Self::QemuDiskLinux),
            "qemu-microvm-disk-linux" => Ok(Self::QemuMicrovmDiskLinux),
            "qemu-minimal-linux" => Ok(Self::QemuMinimalLinux),
            "qemu-microvm-hermit" => Ok(Self::QemuMicrovmHermit),
            "qemu-microvm-minimal-linux" => Ok(Self::QemuMicrovmMinimalLinux),
            s if s.starts_with("firecracker") => Ok(Self::Firecracker),
            "cloud-hypervisor" | "cloud-hypervisor-hermit" | "cloud-hypervisor-linux-alma"
            | "cloud-hypervisor-linux-minimal" => Ok(Self::CloudHypervisor),
            "libkrun-alma-linux" => Ok(Self::LibkrunAlmaLinux),
            other => bail!("unknown platform: {other}"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum GuestImage {
    HermitImage(PathBuf),
    LinuxImage {
        disk: PathBuf,
        kernel: Option<PathBuf>,
        initramfs: Option<PathBuf>,
    },
    KernelAndInitrd {
        kernel: PathBuf,
        initramfs: Option<PathBuf>,
    },
}

#[derive(Debug, Clone)]
pub enum NetworkConfig {
    Tap { name: String },
}

/// Host directory tree mounted into the guest at runtime (Hermit uhyve / virtio-fs).
#[derive(Debug, Clone)]
pub struct AppFolderMount {
    pub host_dir: PathBuf,
    pub guest_dir: String,
    /// virtio-fs tag for vhost-user-fs (Hermit QEMU / Cloud Hypervisor).
    pub virtiofs_tag: Option<String>,
}

impl AppFolderMount {
    /// `host_dir:guest_dir` for uhyve `--file-mapping`.
    pub fn uhyve_mapping(&self) -> String {
        format!("{}:{}", self.host_dir.display(), self.guest_dir)
    }
}

#[derive(Debug, Clone)]
pub struct SpawnOpts {
    pub hypervisor_bin: Option<PathBuf>,
    pub nr_cpus: usize,
    pub memory_mb: u32,
    pub guest: GuestImage,
    /// Firmware or loader for configurations that require it
    pub loader: Option<PathBuf>,
    pub network: Option<NetworkConfig>,
    /// Arguments forwarded to the guest kernel
    pub kernel_args: Vec<String>,
    /// Runtime host→guest directory mount (Hermit only; Linux images bake the tree in).
    pub app_folder: Option<AppFolderMount>,
    /// Guest env vars for uhyve (`KEY=value`); used by snapshot capture, not restore.
    pub guest_env: Vec<String>,
    /// Capture guest serial output into a buffer.
    pub capture_guest_output: bool,
    pub ip_addr: Option<String>,
    pub kernel_hash: Option<PathBuf>,
    pub initrd_hash: Option<PathBuf>,
    /// Should we use SEV or not
    pub sev: bool,
}

impl SpawnOpts {
    /// Hermit kernel arguments: `ip=<addr>/24:<gateway>` when `ip_addr` is set, followed by `kernel_args`.
    pub(crate) fn hermit_kernel_args(&self) -> Vec<String> {
        let mut args = Vec::with_capacity(self.kernel_args.len() + 1);
        if let Some(ip) = &self.ip_addr {
            args.push(format!("ip={ip}/24:{}", crate::benchmarks::HERMIT_GATEWAY));
        }
        args.extend(self.kernel_args.iter().cloned());
        args
    }
}

pub struct VmOutput {
    pub _exit_code: i32,
    pub stdout: Option<String>,
}

pub struct SpawnResult {
    pub vm: VmProcess,
    /// Timestamp immediately before VMM instantiation (`cmd.spawn` / `from_snapshot`).
    pub vmm_spawn_start: Instant,
}

pub enum VmProcess {
    Process { child: Child },
    Thread(JoinHandle<Result<VmOutput, anyhow::Error>>),
}

pub(crate) fn vm_process(child: Child) -> VmProcess {
    VmProcess::Process { child }
}

fn enlarge_pipe_buffer(fd: std::os::unix::io::RawFd) {
    const DESIRED: i32 = 1024 * 1024;
    let _ = unsafe { libc::fcntl(fd, libc::F_SETPIPE_SZ, DESIRED) };
}

impl VmProcess {
    /// Block until the guest has finished. `stdout` is `Some` only when the guest
    /// was spawned with piped stdout ([`SpawnOpts::capture_guest_output`]).
    pub fn wait(self) -> Result<VmOutput> {
        let pid = self.pid();
        let result = match self {
            VmProcess::Process { mut child } => {
                let stdout = child.stdout.take();
                if let Some(stdout) = stdout.as_ref() {
                    use std::os::unix::io::AsRawFd;
                    enlarge_pipe_buffer(stdout.as_raw_fd());
                }
                let status = child.wait().context("wait for guest process")?;
                let stdout = stdout.map(stdout_to_string).transpose()?;
                Ok(VmOutput {
                    _exit_code: status.code().unwrap_or(-1),
                    stdout,
                })
            }
            VmProcess::Thread(handle) => handle
                .join()
                .map_err(|_| anyhow::anyhow!("guest thread panicked"))?,
        };
        if let Some(pid) = pid {
            untrack_guest_pid(pid);
        }
        result
    }

    /// Terminate a long-running guest (e.g. a server) and reap it.
    pub fn kill(mut self) -> Result<()> {
        if let VmProcess::Process { child } = &mut self {
            child.kill().context("kill guest process")?;
        }
        self.wait().map(|_| ())
    }

    /// Returns whether the guest has exited (non-blocking).
    pub fn is_finished(&mut self) -> Result<bool> {
        match self {
            VmProcess::Process { child, .. } => {
                match child.try_wait().context("poll guest process")? {
                    Some(_) => Ok(true),
                    None => Ok(false),
                }
            }
            VmProcess::Thread(handle) => Ok(handle.is_finished()),
        }
    }

    /// OS process id when the guest runs as a child process.
    pub fn pid(&self) -> Option<u32> {
        match self {
            VmProcess::Process { child, .. } => Some(child.id()),
            VmProcess::Thread(_) => None,
        }
    }
}

pub struct VmBatch {
    spawns: Vec<SpawnResult>,
}

impl VmBatch {
    /// Earliest VMM spawn start among guests in this batch.
    pub fn vmm_spawn_start(&self) -> Instant {
        self.spawns
            .iter()
            .map(|spawn| spawn.vmm_spawn_start)
            .min()
            .unwrap_or_else(Instant::now)
    }

    pub fn is_any_running(&mut self) -> Result<bool> {
        for spawn in &mut self.spawns {
            if !spawn.vm.is_finished()? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn wait_all(self) -> Result<()> {
        for spawn in self.spawns {
            spawn.vm.wait()?;
        }
        Ok(())
    }
}

/// Read the host-side MAC of a pre-created TAP device.
pub(crate) fn tap_mac(tap_name: &str) -> Result<String> {
    let path = format!("/sys/class/net/{tap_name}/address");
    let mac = fs::read_to_string(&path)
        .with_context(|| format!("read MAC address from {path}"))?
        .trim()
        .to_owned();
    if mac.len() != 17 || mac.as_bytes().iter().filter(|&&b| b == b':').count() != 5 {
        bail!("invalid MAC address for {tap_name}: {mac:?}");
    }
    Ok(mac)
}

fn stdout_to_string(mut stdout: std::process::ChildStdout) -> Result<String> {
    use std::io::Read;
    let mut buf = String::new();
    stdout
        .read_to_string(&mut buf)
        .context("read captured guest stdout")?;
    Ok(buf)
}

pub trait HypervisorBackend: Debug + Sync {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult>;

    /// Spawn a guest and register its PID for TEST_RUN timeout cleanup.
    fn spawn_guest(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let spawn = self.spawn(opts)?;
        if let Some(pid) = spawn.vm.pid() {
            track_guest_pid(pid);
        }
        Ok(spawn)
    }

    /// Spawn `concurrency` guests. Backends may override this.
    fn spawn_guests(&self, opts: &SpawnOpts, concurrency: usize) -> Result<VmBatch> {
        if concurrency == 0 {
            bail!("concurrency must be at least 1");
        }
        let mut spawns = Vec::with_capacity(concurrency);
        for _ in 0..concurrency {
            spawns.push(self.spawn_guest(opts)?);
        }
        Ok(VmBatch { spawns })
    }
}

/// Translate `kernel_args` entries into `systemd.setenv=ARG<N>=<value>` kernel
/// cmdline tokens for Linux guests where the harness can't deliver argv
/// directly. The `--` Hermit separator is dropped and whitespace is rejected.
pub(crate) fn setenv_tokens(kernel_args: &[String]) -> Result<Vec<String>> {
    kernel_args
        .iter()
        .filter(|arg| arg.as_str() != "--")
        .enumerate()
        .map(|(i, arg)| {
            if arg.chars().any(char::is_whitespace) {
                bail!("kernel_args: whitespace not allowed in {arg:?}");
            }
            Ok(format!("systemd.setenv=ARG{}={arg}", i + 1))
        })
        .collect()
}

/// Kernel cmdline for initrd-based minimal Linux (no systemd).
pub(crate) fn minimal_linux_boot_args(opts: &SpawnOpts) -> String {
    minimal_linux_boot_args_with_reboot(opts, "k")
}

/// Cmdline for QEMU `-M microvm` (guest exits via `isa-debug-exit`, not i8042 reset).
pub(crate) fn minimal_linux_boot_args_microvm(opts: &SpawnOpts) -> String {
    minimal_linux_boot_args_with_reboot(opts, "t")
}

fn minimal_linux_boot_args_with_reboot(opts: &SpawnOpts, reboot: &str) -> String {
    let base = format!("console=ttyS0 earlyprintk=ttyS0 reboot={reboot} panic=-1 selinux=0");
    let mut args = vec![base];
    if let Some(ip) = &opts.ip_addr {
        args.push(format!("ARG1={ip}"));
        args.push("net.ifnames=0".into());
    }
    args.extend(
        opts.kernel_args
            .iter()
            .filter(|a| a.as_str() != "--")
            .cloned(),
    );
    args.join(" ")
}

/// Map `ip_addr` to `ARG1` and remaining `kernel_args` (after `--`) to `ARG2`, …
pub(crate) fn linux_setenv_tokens(opts: &SpawnOpts) -> Result<Vec<String>> {
    let mut args = Vec::new();
    if let Some(ip) = &opts.ip_addr {
        args.push(ip.clone());
    }
    args.extend(
        opts.kernel_args
            .iter()
            .filter(|a| a.as_str() != "--")
            .cloned(),
    );
    setenv_tokens(&args)
}

pub fn from_platform(platform: Platform, opts: &SpawnOpts) -> Result<Box<dyn HypervisorBackend>> {
    Ok(match platform {
        Platform::UhyveHermit => Box::new(UhyveBackend::new(opts).unwrap()),
        Platform::UhyveSnapshotHermit => Box::new(uhyve_snapshot::UhyveSnapshotBackend::new(opts)?),
        Platform::QemuHermit => Box::new(QemuBackend::new(QemuProfile::Hermit)?),
        Platform::QemuDiskLinux => Box::new(QemuBackend::new(QemuProfile::DiskLinux)?),
        Platform::QemuMicrovmDiskLinux => {
            Box::new(QemuMicrovmBackend::new(QemuProfile::KernelAndInitrd)?)
        }
        Platform::QemuMinimalLinux => Box::new(QemuBackend::new(QemuProfile::KernelAndInitrd)?),
        Platform::QemuMicrovmHermit => Box::new(QemuMicrovmBackend::new(QemuProfile::Hermit)?),
        Platform::QemuMicrovmMinimalLinux => {
            Box::new(QemuMicrovmBackend::new(QemuProfile::KernelAndInitrd)?)
        }
        Platform::Firecracker => Box::new(firecracker::FirecrackerBackend::new(opts)?),
        Platform::CloudHypervisor => Box::new(cloud_hypervisor::CloudHypervisorBackend::new()),
        Platform::LibkrunAlmaLinux => Box::new(libkrun::LibkrunBackend),
    })
}

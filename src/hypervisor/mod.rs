mod cloud_hypervisor;
mod firecracker;
mod libkrun;
mod qemu;
mod qemu_microvm;
mod uhyve;
mod uhyve_snapshot;

use std::fmt::Debug;
use std::path::PathBuf;
use std::process::Child;
use std::thread::JoinHandle;

use anyhow::{bail, Context, Result};

pub use qemu::QemuBackend;
pub use uhyve::UhyveBackend;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    UhyveHermit,
    UhyveSnapshotHermit,
    QemuHermit,
    QemuAlmaLinux,
    QemuMinimalLinux,
    QemuMicrovmMinimalLinux,
    FirecrackerMinimalLinux,
    CloudHypervisorAlmaLinux,
    LibkrunAlmaLinux,
}

impl Platform {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "uhyve-hermit" => Ok(Self::UhyveHermit),
            "uhyve-snapshot-hermit" => Ok(Self::UhyveSnapshotHermit),
            "qemu-hermit" => Ok(Self::QemuHermit),
            "qemu-alma-linux" => Ok(Self::QemuAlmaLinux),
            "qemu-minimal-linux" => Ok(Self::QemuMinimalLinux),
            "qemu-microvm-minimal-linux" => Ok(Self::QemuMicrovmMinimalLinux),
            "firecracker-minimal-linux" => Ok(Self::FirecrackerMinimalLinux),
            "cloud-hypervisor-alma-linux" => Ok(Self::CloudHypervisorAlmaLinux),
            "libkrun-alma-linux" => Ok(Self::LibkrunAlmaLinux),
            other => bail!("unknown platform: {other}"),
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::UhyveHermit => "uhyve-hermit",
            Self::UhyveSnapshotHermit => "uhyve-snapshot-hermit",
            Self::QemuHermit => "qemu-hermit",
            Self::QemuAlmaLinux => "qemu-alma-linux",
            Self::QemuMinimalLinux => "qemu-minimal-linux",
            Self::QemuMicrovmMinimalLinux => "qemu-microvm-minimal-linux",
            Self::FirecrackerMinimalLinux => "firecracker-minimal-linux",
            Self::CloudHypervisorAlmaLinux => "cloud-hypervisor-alma-linux",
            Self::LibkrunAlmaLinux => "libkrun-alma-linux",
        }
    }
}

#[derive(Debug, Clone)]
pub enum GuestImage {
    HermitImage(PathBuf),
    LinuxImage(PathBuf),
    LinuxElf(PathBuf),
}

#[derive(Debug, Clone)]
pub struct SpawnOpts {
    pub hypervisor_bin: Option<PathBuf>,
    pub nr_cpus: usize,
    pub memory_mb: u32,
    pub guest: GuestImage,
    /// Hermit loader for QEMU
    pub loader: Option<PathBuf>,
}

pub enum VmProcess {
    Process(Child),
    Thread(JoinHandle<()>),
}
impl VmProcess {
    /// Block until the guest has finished.
    pub fn wait(self) -> Result<()> {
        match self {
            VmProcess::Process(mut child) => {
                child.wait().context("wait for guest process")?;
                Ok(())
            }
            VmProcess::Thread(handle) => {
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("guest thread panicked"))?;
                Ok(())
            }
        }
    }

    // pub fn kill(self) -> Result<()> {
    //     match self {
    //         VmProcess::Process(mut child) => {
    //             child.kill().context("kill guest process")?;
    //             Ok(())
    //         }
    //         VmProcess::Thread(_handle) => {
    //             // TODO: kill guest thread or investigate if necessary
    //             Ok(())
    //         }
    //     }
    // }

    /// OS process id when the guest runs as a child process.
    pub fn pid(&self) -> Option<u32> {
        match self {
            VmProcess::Process(child) => Some(child.id()),
            VmProcess::Thread(_) => None,
        }
    }
}

pub trait HypervisorBackend: Debug {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess>;
}

pub fn from_platform(platform: Platform, opts: &SpawnOpts) -> Result<Box<dyn HypervisorBackend>> {
    Ok(match platform {
        Platform::UhyveHermit => Box::new(UhyveBackend::new(opts).unwrap()),
        Platform::UhyveSnapshotHermit => Box::new(uhyve_snapshot::UhyveSnapshotBackend::new(opts)?),
        Platform::QemuHermit => Box::new(QemuBackend::hermit()?),
        Platform::QemuAlmaLinux => Box::new(QemuBackend::alma_linux()?),
        Platform::QemuMinimalLinux => Box::new(QemuBackend::minimal_linux()?),
        Platform::QemuMicrovmMinimalLinux => Box::new(qemu_microvm::QemuMicrovmBackend),
        Platform::FirecrackerMinimalLinux => Box::new(firecracker::FirecrackerBackend),
        Platform::CloudHypervisorAlmaLinux => Box::new(cloud_hypervisor::CloudHypervisorBackend),
        Platform::LibkrunAlmaLinux => Box::new(libkrun::LibkrunBackend),
    })
}

mod cloud_hypervisor;
mod firecracker;
mod libkrun;
mod qemu;
mod qemu_microvm;
mod uhyve;

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::process::Child;

use anyhow::{bail, Result};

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
pub struct SpawnOpts {
    pub hypervisor_bin: Option<PathBuf>,
    pub memory_mb: u32,
}

impl Default for SpawnOpts {
    fn default() -> Self {
        Self {
            hypervisor_bin: None,
            memory_mb: 2048,
        }
    }
}

pub struct VmProcess {
    pub child: Child,
}

impl Drop for VmProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub trait HypervisorBackend: Debug {
    fn can_run_hermit(&self) -> bool;
    fn can_run_linux(&self) -> bool;

    fn spawn_hermit_image(&self, app: &Path, opts: &SpawnOpts) -> Result<VmProcess>;
    fn spawn_linux_image(&self, disk: &Path, opts: &SpawnOpts) -> Result<VmProcess>;
    fn spawn_linux_elf(&self, kernel: &Path, opts: &SpawnOpts) -> Result<VmProcess>;
}

pub fn from_platform(platform: Platform, opts: &SpawnOpts) -> Result<Box<dyn HypervisorBackend>> {
    match platform {
        Platform::UhyveHermit => Ok(Box::new(UhyveBackend::new(false, opts)?)),
        Platform::UhyveSnapshotHermit => Ok(Box::new(UhyveBackend::new(true, opts)?)),
        Platform::QemuHermit => Ok(Box::new(QemuBackend::hermit()?)),
        Platform::QemuAlmaLinux => Ok(Box::new(QemuBackend::alma_linux()?)),
        Platform::QemuMinimalLinux => Ok(Box::new(QemuBackend::minimal_linux()?)),
        Platform::QemuMicrovmMinimalLinux => Ok(Box::new(qemu_microvm::QemuMicrovmBackend)),
        Platform::FirecrackerMinimalLinux => Ok(Box::new(firecracker::FirecrackerBackend)),
        Platform::CloudHypervisorAlmaLinux => {
            Ok(Box::new(cloud_hypervisor::CloudHypervisorBackend))
        }
        Platform::LibkrunAlmaLinux => Ok(Box::new(libkrun::LibkrunBackend)),
    }
}

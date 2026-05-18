use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug, Clone, Copy)]
enum QemuProfile {
    Hermit,
    AlmaLinux,
    MinimalLinux,
}

#[derive(Debug)]
pub struct QemuBackend {
    profile: QemuProfile,
}

impl QemuBackend {
    pub fn hermit() -> Result<Self> {
        Ok(Self {
            profile: QemuProfile::Hermit,
        })
    }

    pub fn alma_linux() -> Result<Self> {
        Ok(Self {
            profile: QemuProfile::AlmaLinux,
        })
    }

    pub fn minimal_linux() -> Result<Self> {
        Ok(Self {
            profile: QemuProfile::MinimalLinux,
        })
    }

    fn base_args(opts: &SpawnOpts) -> Vec<String> {
        vec![
            "-enable-kvm".into(),
            "-cpu".into(),
            "host".into(),
            "-machine".into(),
            "type=q35".into(),
            "-m".into(),
            format!("{}M", opts.memory_mb),
            "-netdev".into(),
            "id=net00,type=user".into(),
            "-device".into(),
            "virtio-net-pci,netdev=net00".into(),
        ]
    }
}

impl HypervisorBackend for QemuBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match &opts.guest {
            GuestImage::HermitImage(app) => {
                if !matches!(self.profile, QemuProfile::Hermit) {
                    bail!("this QEMU platform does not support Hermit images");
                }
                let mut args = Self::base_args(opts);
                args.push("-kernel".into());
                args.push(path_display(app));
                let child = Command::new("qemu-system-x86_64")
                    .args(&args)
                    .spawn()
                    .context("spawn qemu-system-x86_64 for hermit")?;
                Ok(VmProcess { child })
            }
            GuestImage::LinuxImage(disk) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support Linux disk images");
                }
                let mut args = Self::base_args(opts);
                args.push("-drive".into());
                args.push(format!(
                    "if=virtio,format=qcow2,file={}",
                    path_display(disk)
                ));
                let child = Command::new("qemu-system-x86_64")
                    .args(&args)
                    .spawn()
                    .context("spawn qemu-system-x86_64 for linux image")?;
                Ok(VmProcess { child })
            }
            GuestImage::LinuxElf(kernel) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support linux-elf boot");
                }
                let mut args = Self::base_args(opts);
                args.push("-kernel".into());
                args.push(path_display(kernel));
                let child = Command::new("qemu-system-x86_64")
                    .args(&args)
                    .spawn()
                    .context("spawn qemu-system-x86_64 for linux-elf")?;
                Ok(VmProcess { child })
            }
        }
    }
}

fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

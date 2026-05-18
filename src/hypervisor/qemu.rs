use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};

use super::{HypervisorBackend, SpawnOpts, VmProcess};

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
    fn can_run_hermit(&self) -> bool {
        matches!(self.profile, QemuProfile::Hermit)
    }

    fn can_run_linux(&self) -> bool {
        matches!(
            self.profile,
            QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
        )
    }

    fn spawn_hermit_image(&self, app: &Path, opts: &SpawnOpts) -> Result<VmProcess> {
        if !self.can_run_hermit() {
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

    fn spawn_linux_image(&self, disk: &Path, opts: &SpawnOpts) -> Result<VmProcess> {
        if !self.can_run_linux() {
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

    fn spawn_linux_elf(&self, kernel: &Path, opts: &SpawnOpts) -> Result<VmProcess> {
        if !self.can_run_linux() {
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

fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

use std::process::Command;
use std::{path::Path, process::Stdio};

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
            "-smp".into(),
            format!("{}", opts.nr_cpus),
            // "-machine".into(),
            // "type=q35".into(),
            "-m".into(),
            format!("{}M", opts.memory_mb),
            "-display".into(),
            "none".into(),
            "-serial".into(),
            "stdio".into(),
            // "-netdev".into(),
            // "id=net00,type=user".into(),
            // "-device".into(),
            // "virtio-net-pci,netdev=net00".into(),
        ]
    }
}

impl HypervisorBackend for QemuBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        let proc = match &opts.guest {
            GuestImage::HermitImage(app) => spawn_hermit_image(self.profile, opts, app),
            GuestImage::LinuxImage(disk) => spawn_linux_image(self.profile, opts, disk),
            GuestImage::LinuxElf(kernel) => spawn_linux_elf(self.profile, opts, kernel),
        };

        proc
    }
}

fn spawn_hermit_image(profile: QemuProfile, opts: &SpawnOpts, app: &Path) -> Result<VmProcess> {
    if !matches!(profile, QemuProfile::Hermit) {
        bail!("this QEMU platform does not support Hermit images");
    }
    let loader = opts
        .loader
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("--loader is required when running Hermit on QEMU"))?;
    let mut args = QemuBackend::base_args(opts);
    args.push("-device".into());
    args.push("isa-debug-exit,iobase=0xf4,iosize=0x04".into());

    args.push("-kernel".into());
    args.push(path_display(loader));
    args.push("-initrd".into());
    args.push(path_display(app));

    let child = Command::new("qemu-system-x86_64")
        .args(&args)
        .stdout(Stdio::null())
        .spawn()
        .context("spawn qemu-system-x86_64 for hermit")?;
    Ok(VmProcess::Process(child))
}

fn spawn_linux_image(profile: QemuProfile, opts: &SpawnOpts, disk: &Path) -> Result<VmProcess> {
    if !matches!(profile, QemuProfile::AlmaLinux | QemuProfile::MinimalLinux) {
        bail!("this QEMU platform does not support Linux disk images");
    }
    let mut args = QemuBackend::base_args(opts);
    args.push("-drive".into());
    args.push(format!(
        "if=virtio,format=qcow2,file={}",
        path_display(disk)
    ));
    let child = Command::new("qemu-system-x86_64")
        .args(&args)
        .spawn()
        .context("spawn qemu-system-x86_64 for linux image")?;
    Ok(VmProcess::Process(child))
}

fn spawn_linux_elf(profile: QemuProfile, opts: &SpawnOpts, kernel: &Path) -> Result<VmProcess> {
    if !matches!(profile, QemuProfile::AlmaLinux | QemuProfile::MinimalLinux) {
        bail!("this QEMU platform does not support linux-elf boot");
    }
    let mut args = QemuBackend::base_args(opts);
    args.push("-kernel".into());
    args.push(path_display(kernel));
    let child = Command::new("qemu-system-x86_64")
        .args(&args)
        .spawn()
        .context("spawn qemu-system-x86_64 for linux-elf")?;
    Ok(VmProcess::Process(child))
}

fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

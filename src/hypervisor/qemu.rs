use std::process::Command;
use std::{path::Path, process::Stdio};

use anyhow::{bail, Context, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug, Clone, Copy)]
pub enum QemuProfile {
    Hermit,
    AlmaLinux,
    MinimalLinux,
}

#[derive(Debug)]
pub struct QemuBackend {
    profile: QemuProfile,
}

impl QemuBackend {
    pub fn new(profile: QemuProfile) -> Result<Self> {
        Ok(Self { profile })
    }
    // pub fn hermit() -> Result<Self> {
    //     Ok(Self {
    //         profile: QemuProfile::Hermit,
    //     })
    // }

    // pub fn alma_linux() -> Result<Self> {
    //     Ok(Self {
    //         profile: QemuProfile::AlmaLinux,
    //     })
    // }

    // pub fn minimal_linux() -> Result<Self> {
    //     Ok(Self {
    //         profile: QemuProfile::MinimalLinux,
    //     })
    // }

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
        let base_args = QemuBackend::base_args(opts);
        let proc = match &opts.guest {
            GuestImage::HermitImage(app) => {
                if !matches!(self.profile, QemuProfile::Hermit) {
                    bail!("this QEMU platform does not support Hermit images");
                }
                spawn_hermit_image(base_args, app)
            }
            GuestImage::LinuxImage(disk) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support Linux disk images");
                }
                spawn_linux_image(base_args, disk)
            }
            GuestImage::LinuxElf(kernel) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support linux-elf boot");
                }
                spawn_linux_elf(base_args, kernel)
            }
        };

        proc
    }
}

#[derive(Debug)]
pub struct QemuMicrovmBackend {
    profile: QemuProfile,
}

impl QemuMicrovmBackend {
    pub fn new(profile: QemuProfile) -> Result<Self> {
        Ok(Self { profile })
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
            "-M".into(),
            "microvm,x-option-roms=off,pit=off,pic=off,rtc=on,auto-kernel-cmdline=off,acpi=off"
                .into(),
            "-nodefaults".into(),
            // "-netdev".into(),
            // "id=net00,type=user".into(),
            // "-device".into(),
            // "virtio-net-pci,netdev=net00".into(),
            // -global virtio-mmio.force-legacy=off \
            // -netdev tap,id=net0,script=/path/to/hermit-ifup,vhost=on \
            // -device virtio-net-device,netdev=net0,packed=on,mq=on
        ]

        // -kernel /path/to/application \
        //-no-user-config // <<< Maybe helpfu?
        // -accel kvm // same as -enable-kvm?
        // -device isa-debug-exit,iobase=0xf4,iosize=0x04 \ // only for hermit?
    }
}

impl HypervisorBackend for QemuMicrovmBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        println!(
            "QemuBackend::spawn: {:?}, self.profile: {:?}",
            opts, self.profile
        );
        let base_args = QemuMicrovmBackend::base_args(opts);
        let proc = match &opts.guest {
            GuestImage::HermitImage(app) => {
                if !matches!(self.profile, QemuProfile::Hermit) {
                    bail!("this QEMU platform does not support Hermit images");
                }
                spawn_hermit_image(base_args, app)
            }

            GuestImage::LinuxImage(disk) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support Linux disk images");
                }
                spawn_linux_image(base_args, disk)
            }
            GuestImage::LinuxElf(kernel) => {
                if !matches!(
                    self.profile,
                    QemuProfile::AlmaLinux | QemuProfile::MinimalLinux
                ) {
                    bail!("this QEMU platform does not support linux-elf boot");
                }
                spawn_linux_elf(base_args, kernel)
            }
        };

        proc
    }
}

fn spawn_hermit_image(mut args: Vec<String>, app: &Path) -> Result<VmProcess> {
    // let loader = opts
    //     .loader
    //     .as_ref()
    //     .ok_or_else(|| anyhow::anyhow!("--loader is required when running Hermit on QEMU"))?;
    // let mut args = QemuBackend::base_args(opts);
    args.push("-device".into());
    args.push("isa-debug-exit,iobase=0xf4,iosize=0x04".into());
    args.push("-kernel".into());
    args.push(path_display(app));
    // args.push("-initrd".into());
    // args.push(path_display(app));

    println!("spawn_hermit_image: {:?}", args);

    let child = Command::new("qemu-system-x86_64")
        .args(&args)
        .stdout(Stdio::null())
        .spawn()
        .context("spawn qemu-system-x86_64 for hermit")?;
    Ok(VmProcess::Process(child))
}

fn spawn_linux_image(mut args: Vec<String>, disk: &Path) -> Result<VmProcess> {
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

fn spawn_linux_elf(mut args: Vec<String>, kernel: &Path) -> Result<VmProcess> {
    args.push("-kernel".into());
    args.push(path_display(kernel));
    let child = Command::new("qemu-system-x86_64")
        .args(&args)
        .spawn()
        .context("spawn qemu-system-x86_64 for linux-elf")?;
    Ok(VmProcess::Process(child))
}

pub(crate) fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

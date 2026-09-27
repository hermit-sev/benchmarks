use std::fmt;
use std::process::Command;
use std::time::Instant;
use std::{path::Path, process::Stdio};

use anyhow::{bail, Context, Result};

use crate::hypervisor::NetworkConfig;

use super::{
    linux_setenv_tokens, minimal_linux_boot_args_microvm, virtiofsd::{self, virtiofs_tag},
    GuestImage, HypervisorBackend, SpawnOpts, SpawnResult, vm_process,
};

#[derive(Debug, Clone, Copy)]
pub enum QemuProfile {
    Hermit,
    DiskLinux,
    KernelAndInitrd,
}

#[derive(Debug, Clone, Copy)]
enum Transport {
    Pci,
    Mmio,
}

pub struct QemuBackend {
    profile: QemuProfile,
    virtiofsd: virtiofsd::SharedVirtiofsd,
}

impl fmt::Debug for QemuBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QemuBackend")
            .field("profile", &self.profile)
            .finish()
    }
}

impl QemuBackend {
    pub fn new(profile: QemuProfile) -> Result<Self> {
        Ok(Self {
            profile,
            virtiofsd: virtiofsd::SharedVirtiofsd::new(),
        })
    }

    fn base_args(opts: &SpawnOpts) -> Vec<String> {
        qemu_base_args(opts, &Transport::Pci)
    }
}

impl HypervisorBackend for QemuBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let mut base_args = QemuBackend::base_args(opts);
        let proc = match &opts.guest {
            GuestImage::HermitImage(app) => {
                if !matches!(self.profile, QemuProfile::Hermit) {
                    bail!("this QEMU platform does not support Hermit images");
                }
                args_append_args(&mut base_args, opts.kernel_args.join(" ").as_str());
                let loader = opts.loader.as_ref().ok_or_else(|| {
                    anyhow::anyhow!("--loader is required when running Hermit on QEMU")
                })?;
                append_virtiofs_pci(&self.virtiofsd, &mut base_args, opts)?;
                spawn_hermit_image(base_args, app, Some(loader), opts.capture_guest_output)
            }
            GuestImage::LinuxImage {
                disk,
                kernel,
                initramfs,
            } => {
                if !matches!(self.profile, QemuProfile::DiskLinux) {
                    bail!("this QEMU platform does not support Linux disk images");
                }
                let kernel = kernel
                    .as_ref()
                    .context("--kernel is required for QEMU Linux disk boot so we can pass arguments to the kernel")?;
                // vda4 matches the AlmaLinux 10 GenericCloud layout.
                let mut cmdline = String::from(
                    "console=ttyS0 reboot=k panic=1 root=/dev/vda4 ro systemd.volatile=overlay selinux=0",
                );
                for token in linux_setenv_tokens(opts)? {
                    cmdline.push(' ');
                    cmdline.push_str(&token);
                }
                // Force NIC naming to `eth0` so the systemd service's
                // hardcoded `ip link set eth0 …` matches the real device.
                if opts.ip_addr.is_some() {
                    cmdline.push_str(" net.ifnames=0");
                }
                args_append_args(&mut base_args, &cmdline);
                spawn_linux_image_direct(
                    base_args,
                    disk,
                    kernel,
                    initramfs.as_deref(),
                    &Transport::Pci,
                    opts.capture_guest_output,
                )
            }
            GuestImage::KernelAndInitrd { kernel, initramfs } => {
                if !matches!(self.profile, QemuProfile::KernelAndInitrd) {
                    bail!("this QEMU platform does not support linux-elf boot");
                }
                spawn_linux_elf(
                    base_args,
                    kernel,
                    initramfs.as_deref(),
                    opts.capture_guest_output,
                )
            }
        };

        proc
    }
}

pub struct QemuMicrovmBackend {
    profile: QemuProfile,
    virtiofsd: virtiofsd::SharedVirtiofsd,
}

impl fmt::Debug for QemuMicrovmBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QemuMicrovmBackend")
            .field("profile", &self.profile)
            .finish()
    }
}

impl QemuMicrovmBackend {
    pub fn new(profile: QemuProfile) -> Result<Self> {
        Ok(Self {
            profile,
            virtiofsd: virtiofsd::SharedVirtiofsd::new(),
        })
    }

    fn base_args(opts: &SpawnOpts) -> Vec<String> {
        let mut base_args = qemu_base_args(opts, &Transport::Mmio);
        base_args.push("-M".into());
        base_args.push(
            match &opts.guest {
                GuestImage::HermitImage(_) => {
                    "microvm,x-option-roms=off,pit=off,pic=off,rtc=on,auto-kernel-cmdline=off,acpi=off"
                }
                GuestImage::LinuxImage { .. } | GuestImage::KernelAndInitrd { .. } => {
                    "microvm,x-option-roms=off,pit=off,pic=off,rtc=on,acpi=off"
                }
            }.into()
        );
        base_args.push("-nodefaults".into());
        base_args
    }
}

impl HypervisorBackend for QemuMicrovmBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let mut base_args = QemuMicrovmBackend::base_args(opts);
        let proc = match &opts.guest {
            GuestImage::HermitImage(app) => {
                if !matches!(self.profile, QemuProfile::Hermit) {
                    bail!("this QEMU platform does not support Hermit images");
                }
                if let Some(ip_addr) = &opts.ip_addr {
                    args_append_args(
                        &mut base_args,
                        format!(
                            "ip={}/24:{} {}",
                            ip_addr,
                            crate::benchmarks::HERMIT_GATEWAY,
                            opts.kernel_args.join(" ")
                        )
                        .as_str(),
                    );
                } else {
                    args_append_args(
                        &mut base_args,
                        opts.kernel_args.join(" ").to_string().as_str(),
                    );
                }
                if opts.loader.is_some() {
                    return Err(anyhow::anyhow!(
                        "--loader is not supported when running Hermit on QEMU MicroVM"
                    ));
                }
                append_virtiofs_mmio(&self.virtiofsd, &mut base_args, opts)?;
                spawn_hermit_image(base_args, app, None, opts.capture_guest_output)
            }

            GuestImage::LinuxImage { disk, .. } => {
                if !matches!(self.profile, QemuProfile::DiskLinux) {
                    bail!("this QEMU platform does not support Linux disk images");
                }
                if !opts.kernel_args.is_empty() {
                    bail!("kernel arguments are not supported when running Linux on QEMU");
                }
                spawn_linux_image(base_args, disk, &Transport::Mmio, opts.capture_guest_output)
            }
            GuestImage::KernelAndInitrd { kernel, initramfs } => {
                if !matches!(self.profile, QemuProfile::KernelAndInitrd) {
                    bail!("this QEMU platform does not support linux-elf boot");
                }
                args_append_args(&mut base_args, &minimal_linux_boot_args_microvm(opts));
                // ACPI is disabled in microvm, so the guest exits by writing to
                // this debug-exit ISA port instead of using ACPI power-off.
                base_args.push("-device".into());
                base_args.push("isa-debug-exit,iobase=0xf4,iosize=0x04".into());

                spawn_linux_elf(
                    base_args,
                    kernel,
                    initramfs.as_deref(),
                    opts.capture_guest_output,
                )
            }
        };

        proc
    }
}

fn qemu_base_args(opts: &SpawnOpts, transport: &Transport) -> Vec<String> {
    let mut args = vec![
        "-enable-kvm".into(),
        "-cpu".into(),
        "host".into(),
        "-smp".into(),
        format!("{}", opts.nr_cpus),
        "-m".into(),
        format!("{}M", opts.memory_mb),
        "-display".into(),
        "none".into(),
        "-serial".into(),
        "stdio".into(),
        "-no-reboot".into(),
    ];
    if let Some(network) = &opts.network {
        args_append_network(&mut args, network, transport);
    }
    args
}

fn args_append_network(args: &mut Vec<String>, network: &NetworkConfig, transport: &Transport) {
    match network {
        NetworkConfig::Tap { name } => {
            args.push("-netdev".into());
            args.push(format!(
                "tap,id=net0,ifname={name},script=no,downscript=no,vhost=on"
            ));
            args.push("-device".into());
            match transport {
                Transport::Pci => {
                    args.push("virtio-net-pci,netdev=net0,disable-legacy=on".into());
                }
                Transport::Mmio => {
                    args.push("virtio-net-device,netdev=net0,packed=on,mq=on".into());
                    args.push("-global".into());
                    args.push("virtio-mmio.force-legacy=off".into());
                }
            }
        }
    }
}

fn args_append_args(args: &mut Vec<String>, arg: &str) {
    args.push("-append".into());
    args.push(arg.into());
}

fn args_append_hermit_image(args: &mut Vec<String>, app: &Path, loader: Option<&Path>) {
    args.push("-device".into());
    args.push("isa-debug-exit,iobase=0xf4,iosize=0x04".into());
    if let Some(loader) = loader {
        args.push("-kernel".into());
        args.push(path_display(loader));
        args.push("-initrd".into());
        args.push(path_display(app));
    } else {
        args.push("-kernel".into());
        args.push(path_display(app));
    }
}

fn append_virtiofs_pci(
    virtiofsd: &virtiofsd::SharedVirtiofsd,
    args: &mut Vec<String>,
    opts: &SpawnOpts,
) -> Result<()> {
    let Some(mount) = &opts.app_folder else {
        return Ok(());
    };
    let tag = virtiofs_tag(mount)?;
    virtiofsd.append_qemu_pci(args, mount, tag, opts.memory_mb)
}

fn append_virtiofs_mmio(
    virtiofsd: &virtiofsd::SharedVirtiofsd,
    args: &mut Vec<String>,
    opts: &SpawnOpts,
) -> Result<()> {
    let Some(mount) = &opts.app_folder else {
        return Ok(());
    };
    let tag = virtiofs_tag(mount)?;
    virtiofsd.append_qemu_mmio(args, mount, tag, opts.memory_mb)
}

fn spawn_hermit_image(
    args: Vec<String>,
    app: &Path,
    loader: Option<&Path>,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    let mut args = args;
    args_append_hermit_image(&mut args, app, loader);
    spawn_qemu(&args, capture_guest_output)
}

fn spawn_linux_image(
    mut args: Vec<String>,
    disk: &Path,
    transport: &Transport,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    args.push("-drive".into());
    args.push(format!(
        "if=none,format=qcow2,readonly=on,file={},id=disk0",
        path_display(disk)
    ));
    args.push("-device".into());
    match transport {
        Transport::Pci => args.push("virtio-blk-pci,drive=disk0,disable-legacy=on".into()),
        Transport::Mmio => args.push("virtio-blk-device,drive=disk0".into()),
    }
    spawn_qemu(&args, capture_guest_output)
}

/// Direct kernel/initrd boot from a Linux disk image. The drive is attached
/// `readonly=on` so guest writes (e.g. systemd state) don't bump the qcow2's
/// mtime and trigger spurious rebuilds; pair with `systemd.volatile=overlay`
/// in the cmdline so the guest still has a writable view.
fn spawn_linux_image_direct(
    mut args: Vec<String>,
    disk: &Path,
    kernel: &Path,
    initramfs: Option<&Path>,
    transport: &Transport,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    args.push("-kernel".into());
    args.push(path_display(kernel));
    if let Some(initramfs) = initramfs {
        args.push("-initrd".into());
        args.push(path_display(initramfs));
    }
    args.push("-drive".into());
    args.push(format!(
        "if=none,format=qcow2,readonly=on,file={},id=disk0",
        path_display(disk)
    ));
    args.push("-device".into());
    match transport {
        Transport::Pci => args.push("virtio-blk-pci,drive=disk0,disable-legacy=on".into()),
        Transport::Mmio => args.push("virtio-blk-device,drive=disk0".into()),
    }
    spawn_qemu(&args, capture_guest_output)
}

fn spawn_linux_elf(
    mut args: Vec<String>,
    kernel: &Path,
    initramfs: Option<&Path>,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    args.push("-kernel".into());
    args.push(path_display(kernel));
    if let Some(initramfs) = initramfs {
        args.push("-initrd".into());
        args.push(path_display(initramfs));
    }
    spawn_qemu(&args, capture_guest_output)
}

fn spawn_qemu(args: &[String], capture_guest_output: bool) -> Result<SpawnResult> {
    let mut cmd = Command::new("qemu-system-x86_64");
    cmd.args(args);
    if capture_guest_output {
        cmd.stdout(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null());
    }
    let vmm_spawn_start = Instant::now();
    let child = cmd.spawn().context("spawn qemu-system-x86_64")?;
    Ok(SpawnResult {
        vm: vm_process(child),
        vmm_spawn_start,
    })
}

pub(crate) fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

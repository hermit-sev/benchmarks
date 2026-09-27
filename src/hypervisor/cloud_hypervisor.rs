use anyhow::{Context, Result};
use std::fmt;
use std::process::Command;
use std::time::Instant;
use std::{path::Path, process::Stdio};

use crate::hypervisor::NetworkConfig;

use super::{
    linux_setenv_tokens, minimal_linux_boot_args, tap_mac,
    virtiofsd::{self, virtiofs_tag},
    vm_process, GuestImage, HypervisorBackend, SpawnOpts, SpawnResult,
};

pub struct CloudHypervisorBackend {
    virtiofsd: virtiofsd::SharedVirtiofsd,
}

impl fmt::Debug for CloudHypervisorBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CloudHypervisorBackend").finish()
    }
}

impl CloudHypervisorBackend {
    pub fn new() -> Self {
        Self {
            virtiofsd: virtiofsd::SharedVirtiofsd::new(),
        }
    }
}

impl HypervisorBackend for CloudHypervisorBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let mut args = base_args(opts)?;
        match &opts.guest {
            GuestImage::HermitImage(app) => {
                let cmdline = opts.hermit_kernel_args().join(" ");
                append_virtiofs(&self.virtiofsd, &mut args, opts)?;
                spawn_pvh(args, app, &cmdline, opts.capture_guest_output)
            }
            GuestImage::LinuxImage {
                disk,
                kernel,
                initramfs,
            } => {
                let kernel = kernel
                    .as_ref()
                    .context("--kernel is required for cloud-hypervisor Linux disk boot")?;
                // vda4 matches is the AlmaLinux 10 GenericCloud layout.
                // `ro` + `systemd.volatile=overlay` lets us mark the host disk
                // read-only (see `readonly=on` below) while still letting systemd
                // boot: /etc becomes an overlayfs and /var a tmpfs.
                const DEFAULT_CMDLINE: &str =
                    "console=ttyS0 reboot=k panic=1 root=/dev/vda4 ro systemd.volatile=overlay selinux=0";
                let mut cmdline = DEFAULT_CMDLINE.to_string();
                for token in linux_setenv_tokens(opts)? {
                    cmdline.push(' ');
                    cmdline.push_str(&token);
                }
                // Force NIC naming to `eth0` so the systemd service's
                // hardcoded `ip link set eth0 …` matches the real device.
                if opts.ip_addr.is_some() {
                    cmdline.push_str(" net.ifnames=0");
                }
                spawn_linux_disk(
                    args,
                    kernel,
                    initramfs.as_deref(),
                    disk,
                    &cmdline,
                    opts.capture_guest_output,
                )
            }
            GuestImage::KernelAndInitrd { kernel, initramfs } => {
                let cmdline = minimal_linux_boot_args(opts);
                spawn_linux_elf(
                    args,
                    kernel,
                    initramfs.as_deref(),
                    &cmdline,
                    opts.capture_guest_output,
                )
            }
        }
    }
}

fn append_virtiofs(
    virtiofsd: &virtiofsd::SharedVirtiofsd,
    args: &mut Vec<String>,
    opts: &SpawnOpts,
) -> Result<()> {
    let Some(mount) = &opts.app_folder else {
        return Ok(());
    };
    let tag = virtiofs_tag(mount)?;
    virtiofsd.append_cloud_hypervisor_fs(args, mount, tag)?;
    if let Some(idx) = args.iter().position(|a| a == "--memory") {
        if let Some(mem) = args.get_mut(idx + 1) {
            if !mem.contains("shared=on") {
                mem.push_str(",shared=on");
            }
        }
    }
    Ok(())
}

fn base_args(opts: &SpawnOpts) -> Result<Vec<String>> {
    let mut args = vec![
        "--cpus".into(),
        format!("boot={}", opts.nr_cpus),
        "--memory".into(),
        format!("size={}M", opts.memory_mb),
        "--console".into(),
        "off".into(),
        "--serial".into(),
        "tty".into(),
    ];

    if let Some(network) = &opts.network {
        match network {
            NetworkConfig::Tap { name } => {
                let mac = tap_mac(name)?;
                args.push("--net".into());
                // Pin guest MAC to the TAP address so the host ARP cache stays valid
                // across reboots. TSO/UFO break inbound TCP on Alma Linux.
                args.push(format!(
                    "tap={},mac={},offload_tso=off,offload_ufo=off",
                    name, mac
                ));
            }
        }
    }

    Ok(args)
}

fn append_cmdline(args: &mut Vec<String>, cmdline: &str) {
    if cmdline.is_empty() {
        return;
    }
    args.push("--cmdline".into());
    if cmdline.chars().nth(0).unwrap() == '-' {
        args.push(format!("\\{cmdline}"));
    } else {
        args.push(cmdline.into());
    }
}

fn spawn_pvh(
    mut args: Vec<String>,
    app: &Path,
    cmdline: &str,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    append_cmdline(&mut args, cmdline);
    args.push("--kernel".into());
    args.push(app.to_string_lossy().into_owned());
    spawn(&args, capture_guest_output, "pvh")
}

fn spawn_linux_disk(
    mut args: Vec<String>,
    kernel: &Path,
    initramfs: Option<&Path>,
    disk: &Path,
    cmdline: &str,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    append_cmdline(&mut args, cmdline);
    args.push("--kernel".into());
    args.push(kernel.to_string_lossy().into_owned());
    if let Some(initramfs) = initramfs {
        args.push("--initramfs".into());
        args.push(initramfs.to_string_lossy().into_owned());
    }
    args.push("--disk".into());
    args.push(format!("path={},readonly=on", disk.to_string_lossy()));
    spawn(&args, capture_guest_output, "linux-disk")
}

fn spawn_linux_elf(
    mut args: Vec<String>,
    kernel: &Path,
    initramfs: Option<&Path>,
    cmdline: &str,
    capture_guest_output: bool,
) -> Result<SpawnResult> {
    append_cmdline(&mut args, cmdline);
    args.push("--kernel".into());
    args.push(kernel.to_string_lossy().into_owned());
    if let Some(initramfs) = initramfs {
        args.push("--initramfs".into());
        args.push(initramfs.to_string_lossy().into_owned());
    }
    spawn(&args, capture_guest_output, "linux-initrd")
}

fn spawn(args: &[String], capture_guest_output: bool, label: &str) -> Result<SpawnResult> {
    let vmm_spawn_start = Instant::now();
    let child = Command::new("./cloud-hypervisor-static")
        .args(args)
        .stdout(if capture_guest_output {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null()) // cloud-hypervisor warns about already present tap devices -> ignore stderr
        .spawn()
        .with_context(|| format!("spawn cloud-hypervisor-static for {label}"))?;
    Ok(SpawnResult {
        vm: vm_process(child),
        vmm_spawn_start,
    })
}

use anyhow::{bail, Context, Result};
use std::process::Command;
use std::{path::Path, process::Stdio};

use crate::hypervisor::NetworkConfig;

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct CloudHypervisorBackend;

impl HypervisorBackend for CloudHypervisorBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        let args = base_args(opts);
        match &opts.guest {
            GuestImage::HermitImage(app) => spawn_pvh(args, app, opts.capture_guest_output),
            GuestImage::LinuxImage { .. } | GuestImage::KernelAndInitrd { .. } => {
                bail!("cloud-hypervisor backend is not yet implemented")
            }
        }
    }
}

fn base_args(opts: &SpawnOpts) -> Vec<String> {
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

    if !opts.kernel_args.is_empty() {
        args.push("--cmdline".into());
        let cmdline = opts.kernel_args.join(" ");
        // Cloud Hypervisor requires escaped hyphens in the cmdline, otherwise it will interpret them as cloud-hypervisor options.
        args.push(cmdline.replace('-', r"\-"));
    }

    if let Some(network) = &opts.network {
        match network {
            NetworkConfig::Tap { name } => {
                args.push("--net".into());
                args.push(format!("tap={}", name));
            }
        }
    }

    args
}

fn spawn_pvh(mut args: Vec<String>, app: &Path, capture_guest_output: bool) -> Result<VmProcess> {
    args.push("--kernel".into());
    args.push(app.to_string_lossy().into_owned());
    let child = Command::new("./cloud-hypervisor-static")
        .args(&args)
        .stdout(if capture_guest_output {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null()) // cloud-hypervisor warns about already present tap devices -> ignore stderr
        .spawn()
        .context("spawn cloud-hypervisor-static for pvh")?;
    Ok(VmProcess::Process(child))
}

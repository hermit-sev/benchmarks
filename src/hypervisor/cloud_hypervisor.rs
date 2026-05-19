use anyhow::{bail, Context, Result};
use std::process::Command;
use std::{path::Path, process::Stdio};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct CloudHypervisorBackend;

impl HypervisorBackend for CloudHypervisorBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        let args = base_args(opts);
        match &opts.guest {
            GuestImage::HermitImage(app) => spawn_pvh(args, app),
            GuestImage::LinuxImage(_) | GuestImage::LinuxElf(_) => {
                bail!("cloud-hypervisor backend is not yet implemented")
            }
        }
    }
}

fn base_args(opts: &SpawnOpts) -> Vec<String> {
    vec![
        "--cpus".into(),
        format!("boot={}", opts.nr_cpus),
        "--memory".into(),
        format!("size={}M", opts.memory_mb),
        "--console".into(),
        "off".into(),
        "--serial".into(),
        "tty".into(),
    ]
}

fn spawn_pvh(mut args: Vec<String>, app: &Path) -> Result<VmProcess> {
    args.push("--kernel".into());
    args.push(app.to_string_lossy().into_owned());
    let child = Command::new("./cloud-hypervisor-static")
        .args(&args)
        .stdout(Stdio::null())
        .spawn()
        .context("spawn cloud-hypervisor-static for pvh")?;
    Ok(VmProcess::Process(child))
}

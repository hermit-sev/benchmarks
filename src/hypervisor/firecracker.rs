use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct FirecrackerBackend {
    hypervisor_bin: PathBuf,
    config_path: PathBuf,
    work_dir: PathBuf,
}

impl FirecrackerBackend {
    pub fn new(opts: &SpawnOpts) -> Result<Self> {
        let kernel = match &opts.guest {
            GuestImage::HermitImage(path) | GuestImage::LinuxElf(path) => path.clone(),
            GuestImage::LinuxImage(_) => bail!("firecracker does not support Linux disk images"),
        };

        let hypervisor_bin = opts
            .hypervisor_bin
            .clone()
            .context("--hypervisor-bin is required for firecracker")?;

        let dir = tempfile::Builder::new()
            .prefix("firecracker-vm-")
            .tempdir()
            .context("create firecracker tempdir")?;
        let config_path = dir.path().join("config.json");
        let work_dir = dir.keep();

        let config = VmConfig {
            boot_source: BootSource {
                kernel_image_path: kernel.to_string_lossy().into_owned(),
                boot_args: String::new(),
            },
            drives: Vec::new(),
            machine_config: MachineConfiguration {
                vcpu_count: opts.nr_cpus,
                mem_size_mib: opts.memory_mb,
                smt: false,
            },
        };
        let json =
            serde_json::to_string_pretty(&config).context("serialize firecracker vm config")?;
        fs::write(&config_path, json).context("write firecracker vm config")?;

        Ok(Self {
            hypervisor_bin,
            config_path,
            work_dir,
        })
    }

    fn spawn_firecracker(&self) -> Result<VmProcess> {
        let (_log_file, log_path) = tempfile::Builder::new()
            .prefix("firecracker-")
            .suffix(".log")
            .tempfile_in(&self.work_dir)
            .context("create firecracker log file")?
            .keep()
            .map_err(|e| anyhow::anyhow!("keep firecracker log file: {e}"))?;

        let child = Command::new(&self.hypervisor_bin)
            .arg("--no-api")
            .arg("--config-file")
            .arg(&self.config_path)
            .arg("--log-path")
            .arg(&log_path)
            .arg("--enable-pci")
            .stdout(Stdio::null())
            .stderr(Stdio::null()) // A regular shutdown produces an error message in firecracer -> ignore stderr
            .spawn()
            .with_context(|| {
                format!(
                    "spawn {} with config {}",
                    self.hypervisor_bin.display(),
                    self.config_path.display()
                )
            })?;

        Ok(VmProcess::Process(child))
    }
}

impl HypervisorBackend for FirecrackerBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match &opts.guest {
            GuestImage::HermitImage(_) | GuestImage::LinuxElf(_) => self.spawn_firecracker(),
            GuestImage::LinuxImage(_) => bail!("firecracker does not support Linux disk images"),
        }
    }
}

#[derive(Serialize)]
struct VmConfig {
    #[serde(rename = "boot-source")]
    boot_source: BootSource,
    drives: Vec<serde_json::Value>,
    #[serde(rename = "machine-config")]
    machine_config: MachineConfiguration,
}

#[derive(Serialize)]
struct BootSource {
    kernel_image_path: String,
    boot_args: String,
}

#[derive(Serialize)]
struct MachineConfiguration {
    vcpu_count: usize,
    mem_size_mib: u32,
    smt: bool,
}

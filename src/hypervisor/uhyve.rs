use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Context, Result};

use super::{GuestImage, HypervisorBackend, NetworkConfig, SpawnOpts, SpawnResult, vm_process};

#[derive(Debug)]
pub struct UhyveBackend {
    binary: std::path::PathBuf,
}
impl UhyveBackend {
    pub fn new(opts: &SpawnOpts) -> Result<Self> {
        let binary = opts
            .hypervisor_bin
            .clone()
            .ok_or_else(|| anyhow::anyhow!("--hypervisor-bin is required for uhyve platforms"))?;

        Ok(Self { binary })
    }
}

impl HypervisorBackend for UhyveBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        match &opts.guest {
            GuestImage::HermitImage(app) => {
                let mut cmd = Command::new(&self.binary);
                cmd.arg(app);
                cmd.arg("-m").arg(format!("{}Mi", opts.memory_mb));
                cmd.arg("-c").arg(opts.nr_cpus.to_string());
                cmd.arg("--file-isolation=none");
                cmd.arg("--no-aslr");
                if opts.sev {
                    cmd.arg("--sev");
                }

                if let Some(mount) = &opts.app_folder {
                    cmd.arg("--file-mapping").arg(mount.uhyve_mapping());
                }

                if let Some(net) = &opts.network {
                    cmd.arg("-n").arg(match net {
                        NetworkConfig::Tap { name } => format!("tap:{name}"),
                    });
                }

                if opts.capture_guest_output {
                    cmd.stdout(Stdio::piped());
                } else {
                    cmd.stdout(Stdio::null());
                }

                cmd.arg("--");
                if let Some(ip_addr) = &opts.ip_addr {
                    cmd.arg(format!(
                        "ip={ip_addr}/24:{}",
                        crate::benchmarks::HERMIT_GATEWAY
                    ));
                }
                cmd.args(&opts.kernel_args);

                let vmm_spawn_start = Instant::now();
                let child = cmd.spawn().with_context(|| {
                    format!(
                        "spawn {} with hermit image {}",
                        self.binary.display(),
                        app.display()
                    )
                })?;

                Ok(SpawnResult {
                    vm: vm_process(child),
                    vmm_spawn_start,
                })
            }
            GuestImage::LinuxImage { .. } => bail!("uhyve does not support Linux disk images"),
            GuestImage::KernelAndInitrd { .. } => bail!("uhyve does not support linux-elf boot"),
        }
    }
}

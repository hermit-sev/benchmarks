use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct UhyveBackend {
    snapshot: bool,
    binary: std::path::PathBuf,
}
impl UhyveBackend {
    pub fn new(snapshot: bool, opts: &SpawnOpts) -> Result<Self> {
        let binary = opts
            .hypervisor_bin
            .clone()
            .ok_or_else(|| anyhow::anyhow!("--hypervisor-bin is required for uhyve platforms"))?;

        Ok(Self { snapshot, binary })
    }
}

impl HypervisorBackend for UhyveBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match &opts.guest {
            GuestImage::HermitImage(app) => {
                let mut cmd = Command::new(&self.binary);
                cmd.arg(app);
                cmd.arg("-m").arg(format!("{}Mi", opts.memory_mb));
                cmd.arg("--file-isolation=none");
                cmd.stdout(Stdio::null());

                // if self.snapshot {
                //     cmd.arg("--snapshot");
                // }

                // println!("spawn: {:?}", cmd);
                let child = cmd.spawn().with_context(|| {
                    format!(
                        "spawn {} with hermit image {}",
                        self.binary.display(),
                        app.display()
                    )
                })?;

                Ok(VmProcess { child })
            }
            GuestImage::LinuxImage(_) => bail!("uhyve does not support Linux disk images"),
            GuestImage::LinuxElf(_) => bail!("uhyve does not support linux-elf boot"),
        }
    }
}

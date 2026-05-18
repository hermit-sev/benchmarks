use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};

use super::{HypervisorBackend, SpawnOpts, VmProcess};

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
    fn can_run_hermit(&self) -> bool {
        true
    }

    fn can_run_linux(&self) -> bool {
        false
    }

    fn spawn_hermit_image(&self, app: &Path, opts: &SpawnOpts) -> Result<VmProcess> {
        let mut cmd = Command::new(&self.binary);
        cmd.arg(app);
        cmd.arg("-m").arg(format!("{}M", opts.memory_mb));

        // if self.snapshot {
        //     cmd.arg("--snapshot");
        // }

        let _ = opts;

        let child = cmd.spawn().with_context(|| {
            format!(
                "spawn {} with hermit image {}",
                self.binary.display(),
                app.display()
            )
        })?;

        Ok(VmProcess { child })
    }

    fn spawn_linux_image(&self, _disk: &Path, _opts: &SpawnOpts) -> Result<VmProcess> {
        bail!("uhyve does not support Linux disk images");
    }

    fn spawn_linux_elf(&self, _kernel: &Path, _opts: &SpawnOpts) -> Result<VmProcess> {
        bail!("uhyve does not support linux-elf boot");
    }
}

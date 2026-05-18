use std::path::Path;

use anyhow::bail;

use super::{HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct FirecrackerBackend;

impl HypervisorBackend for FirecrackerBackend {
    fn can_run_hermit(&self) -> bool {
        false
    }

    fn can_run_linux(&self) -> bool {
        true
    }

    fn spawn_hermit_image(&self, _app: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("firecracker does not support Hermit images");
    }

    fn spawn_linux_image(&self, _disk: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("firecracker backend is not yet implemented");
    }

    fn spawn_linux_elf(&self, _kernel: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("firecracker backend is not yet implemented");
    }
}

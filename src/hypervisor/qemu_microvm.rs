use std::path::Path;

use anyhow::bail;

use super::{HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct QemuMicrovmBackend;

impl HypervisorBackend for QemuMicrovmBackend {
    fn can_run_hermit(&self) -> bool {
        false
    }

    fn can_run_linux(&self) -> bool {
        true
    }

    fn spawn_hermit_image(&self, _app: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("qemu-microvm-minimal-linux does not support Hermit images (not yet implemented)");
    }

    fn spawn_linux_image(&self, _disk: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("qemu-microvm backend is not yet implemented");
    }

    fn spawn_linux_elf(&self, _kernel: &Path, _opts: &SpawnOpts) -> anyhow::Result<VmProcess> {
        bail!("qemu-microvm backend is not yet implemented");
    }
}

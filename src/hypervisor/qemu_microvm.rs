use anyhow::{bail, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct QemuMicrovmBackend;

impl HypervisorBackend for QemuMicrovmBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match opts.guest {
            GuestImage::HermitImage(_) => {
                bail!("qemu-microvm-minimal-linux does not support Hermit images (not yet implemented)")
            }
            GuestImage::LinuxImage(_) | GuestImage::LinuxElf(_) => {
                bail!("qemu-microvm backend is not yet implemented")
            }
        }
    }
}

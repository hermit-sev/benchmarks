use anyhow::{bail, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct FirecrackerBackend;

impl HypervisorBackend for FirecrackerBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match opts.guest {
            GuestImage::HermitImage(_) => bail!("firecracker does not support Hermit images"),
            GuestImage::LinuxImage(_) | GuestImage::LinuxElf(_) => {
                bail!("firecracker backend is not yet implemented")
            }
        }
    }
}

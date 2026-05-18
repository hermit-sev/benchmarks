use anyhow::{bail, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct CloudHypervisorBackend;

impl HypervisorBackend for CloudHypervisorBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match opts.guest {
            GuestImage::HermitImage(_) => bail!("cloud-hypervisor does not support Hermit images"),
            GuestImage::LinuxImage(_) | GuestImage::LinuxElf(_) => {
                bail!("cloud-hypervisor backend is not yet implemented")
            }
        }
    }
}

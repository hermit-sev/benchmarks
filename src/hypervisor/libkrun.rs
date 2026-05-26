use anyhow::{bail, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmProcess};

#[derive(Debug)]
pub struct LibkrunBackend;

impl HypervisorBackend for LibkrunBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        match &opts.guest {
            GuestImage::HermitImage(_) => bail!("libkrun does not support Hermit images"),
            GuestImage::LinuxImage { .. } | GuestImage::KernelAndInitrd { .. } => {
                bail!("libkrun backend is not yet implemented")
            }
        }
    }
}

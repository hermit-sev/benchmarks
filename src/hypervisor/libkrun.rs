use anyhow::{bail, Result};

use super::{GuestImage, HypervisorBackend, SpawnOpts, SpawnResult};

#[derive(Debug)]
pub struct LibkrunBackend;

impl HypervisorBackend for LibkrunBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        match &opts.guest {
            GuestImage::HermitImage(_) => bail!("libkrun does not support Hermit images"),
            GuestImage::LinuxImage { .. } | GuestImage::KernelAndInitrd { .. } => {
                bail!("libkrun backend is not yet implemented")
            }
        }
    }
}

use std::path::PathBuf;

use anyhow::{bail, Result};

use crate::hypervisor::{from_platform, GuestImage, HypervisorBackend, Platform, SpawnOpts};
use clap::{Parser, Subcommand};

pub use crate::benchmarks::BenchmarkKind;

#[derive(Parser)]
#[command(name = "hyperbench", about = "Hypervisor benchmarking harness")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    Run(RunArgs),
}

#[derive(Parser, Clone)]
pub struct RunArgs {
    #[arg(long)]
    pub platform: String,

    #[arg(long, value_enum)]
    pub benchmark: BenchmarkKind,

    #[arg(long)]
    pub iterations: usize,

    #[arg(long)]
    pub out_dir: PathBuf,

    #[arg(long)]
    pub hermit_image: Option<PathBuf>,

    #[arg(long)]
    pub disk: Option<PathBuf>,

    #[arg(long)]
    pub linux_elf: Option<PathBuf>,

    #[arg(long)]
    pub concurrency: Option<usize>,

    #[arg(long)]
    pub hypervisor_bin: Option<PathBuf>,
}
impl RunArgs {
    pub(crate) fn platform(&self) -> Result<Platform> {
        Platform::parse(&self.platform)
    }

    pub(crate) fn spawn_opts(&self) -> Result<SpawnOpts> {
        let guest = if let Some(path) = &self.hermit_image {
            GuestImage::HermitImage(path.clone())
        } else if let Some(path) = &self.disk {
            GuestImage::LinuxImage(path.clone())
        } else if let Some(path) = &self.linux_elf {
            GuestImage::LinuxElf(path.clone())
        } else {
            bail!("one of --hermit-image, --disk, or --linux-elf is required");
        };

        Ok(SpawnOpts {
            hypervisor_bin: self.hypervisor_bin.clone(),
            memory_mb: 2048,
            guest,
        })
    }

    pub(crate) fn backend(&self) -> Result<Box<dyn HypervisorBackend>> {
        let platform = self.platform()?;
        let opts = self.spawn_opts()?;
        from_platform(platform, &opts)
    }
}

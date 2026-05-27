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

    /// Hermit loader binary for `qemu-hermit` (QEMU `-kernel`).
    #[arg(long)]
    pub loader: Option<PathBuf>,

    #[arg(long)]
    pub disk: Option<PathBuf>,

    /// Linux kernel image for direct boot (e.g. `vmlinuz`, `bzImage`).
    #[arg(long)]
    pub kernel: Option<PathBuf>,

    /// Optional initramfs paired with `--kernel`.
    #[arg(long)]
    pub initramfs: Option<PathBuf>,

    #[arg(long, value_delimiter = ',', num_args = 1..)]
    pub concurrency: Option<Vec<usize>>,

    #[arg(long)]
    pub hypervisor_bin: Option<PathBuf>,
}

// Note: `RunArgs` is intentionally kept as the raw CLI input struct.
// Benchmark execution is done via `BenchArgs` (single-concurrency).

#[derive(Clone)]
pub struct BenchArgs {
    pub platform: String,
    pub benchmark: BenchmarkKind,
    pub iterations: usize,
    pub out_dir: PathBuf,
    pub hermit_image: Option<PathBuf>,
    pub loader: Option<PathBuf>,
    pub disk: Option<PathBuf>,
    pub kernel: Option<PathBuf>,
    pub initramfs: Option<PathBuf>,
    pub hypervisor_bin: Option<PathBuf>,
    pub concurrency: usize,
}

impl BenchArgs {
    pub fn from_run_args(run: &RunArgs, concurrency: usize) -> Self {
        Self {
            platform: run.platform.clone(),
            benchmark: run.benchmark,
            iterations: run.iterations,
            out_dir: run.out_dir.clone(),
            hermit_image: run.hermit_image.clone(),
            loader: run.loader.clone(),
            disk: run.disk.clone(),
            kernel: run.kernel.clone(),
            initramfs: run.initramfs.clone(),
            hypervisor_bin: run.hypervisor_bin.clone(),
            concurrency,
        }
    }

    pub(crate) fn platform(&self) -> Result<Platform> {
        Platform::parse(&self.platform)
    }

    pub(crate) fn spawn_opts(&self) -> Result<SpawnOpts> {
        let guest = if let Some(path) = &self.hermit_image {
            GuestImage::HermitImage(path.clone())
        } else if let Some(disk) = &self.disk {
            GuestImage::LinuxImage {
                disk: disk.clone(),
                kernel: self.kernel.clone(),
                initramfs: self.initramfs.clone(),
            }
        } else if let Some(kernel) = &self.kernel {
            GuestImage::KernelAndInitrd {
                kernel: kernel.clone(),
                initramfs: self.initramfs.clone(),
            }
        } else {
            if self.initramfs.is_some() {
                bail!("--initramfs requires --kernel");
            }
            bail!("one of --hermit-image, --disk, or --kernel is required");
        };

        if self.loader.is_some() {
            let platform = self.platform()?;
            let loader_used = matches!(platform, Platform::QemuHermit)
                && matches!(guest, GuestImage::HermitImage(_));
            if !loader_used {
                eprintln!(
                    "warning: --loader is ignored for platform `{}` (only used with qemu-hermit and --hermit-image)",
                    platform.slug(),
                );
            }
        }

        Ok(SpawnOpts {
            hypervisor_bin: self.hypervisor_bin.clone(),
            nr_cpus: 1,
            memory_mb: 2048,
            guest,
            loader: self.loader.clone(),
            network: None,
            kernel_args: Vec::new(),
            capture_guest_output: false,
            ip_addr: None,
        })
    }

    pub(crate) fn backend(&self) -> Result<Box<dyn HypervisorBackend>> {
        let platform = self.platform()?;
        let opts = self.spawn_opts()?;
        from_platform(platform, &opts)
    }
}

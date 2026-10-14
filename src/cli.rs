use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, Result};

use crate::hypervisor::{
    from_platform, AppFolderMount, GuestImage, HypervisorBackend, Platform, SpawnOpts,
};
use clap::{Parser, Subcommand};

pub use crate::benchmarks::BenchmarkKind;

#[derive(Parser)]
#[command(name = "hyperbench", about = "Hypervisor benchmarking harness")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// Show container build and hypervisor output
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Run each benchmark once with a short timeout, to check that it works
    #[arg(long, global = true)]
    pub smoke: bool,
}

static VERBOSE: AtomicBool = AtomicBool::new(false);
static SMOKE: AtomicBool = AtomicBool::new(false);

impl Cli {
    /// Makes the global flags available through [`verbose`] and [`smoke`].
    pub fn set_globals(&self) {
        VERBOSE.store(self.verbose, Ordering::Relaxed);
        SMOKE.store(self.smoke, Ordering::Relaxed);
    }
}

/// `--verbose` is set.
pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// `--smoke` is set.
pub fn smoke() -> bool {
    SMOKE.load(Ordering::Relaxed)
}

#[derive(Subcommand)]
pub enum Command {
    /// List the benchmark runs matching the filters
    List(ListArgs),
    /// Build everything the runnable benchmark runs matching the filters need
    Build {
        /// Keywords (`hello`, `uhyve`, `sev`), all of which must match, or run-ID globs
        /// (`'network-*@firecracker.*'`), any of which must match
        filters: Vec<String>,

        /// Only select runs without a result file
        #[arg(long)]
        missing: bool,
    },
    /// Build and execute the runnable benchmark runs matching the filters
    Run {
        /// Keywords (`hello`, `uhyve`, `sev`), all of which must match, or run-ID globs
        /// (`'network-*@firecracker.*'`), any of which must match
        filters: Vec<String>,

        /// Only select runs without a result file
        #[arg(long)]
        missing: bool,
    },
    /// Execute a single run in this process, regardless of its status
    Exec {
        /// Run ID, e.g. `hello@qemu.hermit`
        run_id: String,
    },
}

#[derive(Parser)]
pub struct ListArgs {
    /// Keywords (`hello`, `uhyve`, `sev`), all of which must match, or run-ID globs
    /// (`'network-*@firecracker.*'`), any of which must match
    pub filters: Vec<String>,

    /// Also list runs that won't run, with the reason
    #[arg(long)]
    pub all: bool,

    /// Only list runs without a result file
    #[arg(long)]
    pub missing: bool,
}

/// Everything the harness needs for one run.
#[derive(Debug, Clone)]
pub struct RunArgs {
    /// Harness platform name, see [`Platform::parse`].
    pub platform: String,
    pub benchmark: BenchmarkKind,
    pub iterations: usize,
    pub measurement_time: Option<Duration>,
    pub memory_mib: Vec<u32>,
    pub cpus: Vec<usize>,
    pub out_file: PathBuf,
    pub hermit_image: Option<PathBuf>,
    pub gramine_executable: Option<PathBuf>,
    /// Hermit loader binary for `qemu-hermit` (QEMU `-kernel`).
    pub loader: Option<PathBuf>,
    pub disk: Option<PathBuf>,
    /// Linux kernel image for direct boot (e.g. `vmlinuz`, `bzImage`).
    pub kernel: Option<PathBuf>,
    /// Optional initramfs paired with `--kernel`.
    pub initramfs: Option<PathBuf>,
    pub concurrency: Option<Vec<usize>>,
    pub hypervisor_bin: Option<PathBuf>,
    /// Host directory mounted into the Hermit guest via virtio-fs.
    pub app_folder_host: Option<PathBuf>,
    /// Run the guest with AMD SEV-SNP
    pub sev: bool,
    /// Hash of the kernel, when running SEVeriFast
    pub kernel_hash: Option<PathBuf>,
    /// Hash of the initramfs, when running SEVeriFast
    pub initrd_hash: Option<PathBuf>,
}

#[derive(Clone)]
pub struct BenchArgs {
    pub platform: String,
    pub benchmark: BenchmarkKind,
    pub iterations: usize,
    pub measurement_time: Option<Duration>,
    pub hermit_image: Option<PathBuf>,
    pub gramine_executable: Option<PathBuf>,
    pub loader: Option<PathBuf>,
    pub disk: Option<PathBuf>,
    pub kernel: Option<PathBuf>,
    pub initramfs: Option<PathBuf>,
    pub hypervisor_bin: Option<PathBuf>,
    pub app_folder_host: Option<PathBuf>,
    pub kernel_hash: Option<PathBuf>,
    pub initrd_hash: Option<PathBuf>,
    pub concurrency: usize,
    pub memory_mib: u32,
    pub cpus: usize,
    pub sev: bool,
}

impl BenchArgs {
    pub fn from_run_args(run: &RunArgs, concurrency: usize, memory_mib: u32, cpus: usize) -> Self {
        Self {
            platform: run.platform.clone(),
            benchmark: run.benchmark,
            iterations: run.iterations,
            measurement_time: run.measurement_time,
            hermit_image: run.hermit_image.clone(),
            loader: run.loader.clone(),
            disk: run.disk.clone(),
            kernel: run.kernel.clone(),
            initramfs: run.initramfs.clone(),
            hypervisor_bin: run.hypervisor_bin.clone(),
            app_folder_host: run.app_folder_host.clone(),
            sev: run.sev,
            kernel_hash: run.kernel_hash.clone(),
            initrd_hash: run.initrd_hash.clone(),
            gramine_executable: run.gramine_executable.clone(),
            memory_mib,
            cpus,
            concurrency,
        }
    }

    pub(crate) fn platform(&self) -> Result<Platform> {
        Platform::parse(&self.platform)
    }

    pub(crate) fn spawn_opts(&self) -> Result<SpawnOpts> {
        let guest = if let Some(path) = &self.hermit_image {
            GuestImage::HermitImage(path.clone())
        } else if let Some(path) = &self.gramine_executable {
            GuestImage::GramineBinary(path.clone())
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
                    self.platform,
                );
            }
        }

        let app_folder = self
            .app_folder_host
            .as_ref()
            .map(|host_dir| AppFolderMount {
                host_dir: host_dir.clone(),
                guest_dir: "/python-root".into(),
                virtiofs_tag: Some("python-root".into()),
            });

        Ok(SpawnOpts {
            hypervisor_bin: self.hypervisor_bin.clone(),
            nr_cpus: self.cpus,
            memory_mb: self.memory_mib,
            guest,
            loader: self.loader.clone(),
            network: None,
            kernel_args: Vec::new(),
            app_folder,
            guest_env: Vec::new(),
            capture_guest_output: false,
            ip_addr: None,
            sev: self.sev,
            kernel_hash: self.kernel_hash.clone(),
            initrd_hash: self.initrd_hash.clone(),
        })
    }

    pub(crate) fn backend(&self) -> Result<Box<dyn HypervisorBackend>> {
        let platform = self.platform()?;
        let opts = self.spawn_opts()?;
        from_platform(platform, &opts)
    }
}

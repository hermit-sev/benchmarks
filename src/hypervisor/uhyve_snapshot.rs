use std::ffi::CString;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Barrier, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use byte_unit::{Byte, Unit};
use uhyvelib::{
    params::{EnvVars, FileSandboxMode, NetworkMode, Output, Params},
    snapshot::{GuestSnapshotStore, RestoreOptions, Snapshot, SnapshotOptions},
    vm::{DefaultBackend, UhyveVm},
};

use super::{GuestImage, HypervisorBackend, NetworkConfig, SpawnOpts, SpawnResult, VmBatch, VmOutput, VmProcess};

fn output_from_spawn_opts(opts: &SpawnOpts) -> Output {
    if opts.capture_guest_output {
        Output::Buffer
    } else {
        Output::None
    }
}

fn params_from_spawn_opts(opts: &SpawnOpts) -> Result<Params> {
    let network = opts.network.as_ref().map(|net| match net {
        NetworkConfig::Tap { name } => NetworkMode::Tap { name: name.clone() },
    });

    let output = output_from_spawn_opts(opts);

    let file_mapping = opts
        .app_folder
        .as_ref()
        .map(|m| vec![m.uhyve_mapping()])
        .unwrap_or_default();

    let env = if opts.guest_env.is_empty() {
        EnvVars::default()
    } else {
        let vars: Vec<&str> = opts.guest_env.iter().map(String::as_str).collect();
        EnvVars::try_from(vars.as_slice()).map_err(|e| anyhow::anyhow!("invalid guest_env: {e}"))?
    };

    Ok(Params {
        cpu_count: (opts.nr_cpus as u32)
            .try_into()
            .context("invalid CPU count")?,
        memory_size: Byte::from_u64_with_unit(opts.memory_mb as u64, Unit::MiB)
            .context("invalid memory size")?
            .try_into()
            .context("convert memory size")?,
        output,
        stats: false,
        aslr: false,
        #[cfg(target_os = "linux")]
        file_isolation: FileSandboxMode::None,
        network,
        kernel_args: opts.kernel_args.clone(),
        file_mapping,
        env,
        ..Default::default()
    })
}

fn restore_options_from_spawn_opts(opts: &SpawnOpts) -> RestoreOptions {
    RestoreOptions {
        network: opts.network.as_ref().map(|net| match net {
            NetworkConfig::Tap { name } => NetworkMode::Tap { name: name.clone() },
        }),
        output: Some(output_from_spawn_opts(opts)),
        new_hermit_ip: opts
            .ip_addr
            .as_ref()
            .map(|ip| CString::from_str(ip).unwrap()),
        new_args: Some(CString::from_str(&opts.kernel_args.join(" ")).unwrap()),
    }
}

fn capture_shared_snapshot(
    kernel_path: PathBuf,
    opts: &SpawnOpts,
) -> Result<Arc<Snapshot<DefaultBackend>>> {
    let store = GuestSnapshotStore::default();
    let mut params = params_from_spawn_opts(opts)?;
    params.snapshot = Some(SnapshotOptions {
        store: store.clone(),
        resume_after_snapshot: false,
    });

    let res = UhyveVm::<DefaultBackend>::new(kernel_path, params)
        .context("snapshot capture VM")?
        .run(None);
    anyhow::ensure!(res.code == 0, "snapshot capture failed: {:?}", res.output);
    Ok(Arc::new(
        store
            .take_snapshot::<DefaultBackend>()
            .context("guest should have produced a snapshot")?,
    ))
}

/// Spawn a thread to restore a guest from a shared snapshot.
/// The `ready` barrier signals the calling thread that restore has finished.
fn spawn_restore_thread(
    snapshot: Arc<Snapshot<DefaultBackend>>,
    opts: &SpawnOpts,
    ready: Arc<Barrier>,
    vmm_spawn_start: Arc<OnceLock<Instant>>,
) -> JoinHandle<Result<VmOutput>> {
    let restore = restore_options_from_spawn_opts(opts);
    thread::spawn(move || -> Result<VmOutput> {
        let _ = vmm_spawn_start.set(Instant::now());
        let vm = UhyveVm::<DefaultBackend>::from_snapshot(snapshot.as_ref(), restore)
            .context("restore VM from snapshot")?;
        ready.wait();
        let res = vm.run(None);
        anyhow::ensure!(res.code == 0, "guest failed: {:?}", res.output);
        Ok(VmOutput {
            _exit_code: res.code,
            stdout: res.output,
        })
    })
}

#[derive(Debug)]
pub struct UhyveSnapshotBackend {
    snapshot: Arc<Snapshot<DefaultBackend>>,
}

impl UhyveSnapshotBackend {
    pub fn new(opts: &SpawnOpts) -> Result<Self> {
        match &opts.guest {
            GuestImage::HermitImage(app) => {
                println!("Capturing shared snapshot for {}", app.display());
                let snapshot = capture_shared_snapshot(app.to_path_buf(), opts)?;
                Ok(Self { snapshot })
            }
            GuestImage::LinuxImage { .. } => bail!("uhyve does not support Linux disk images"),
            GuestImage::KernelAndInitrd { .. } => bail!("uhyve does not support linux-elf boot"),
        }
    }
}

impl HypervisorBackend for UhyveSnapshotBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let ready = Arc::new(Barrier::new(2));
        let vmm_spawn_start = Arc::new(OnceLock::new());
        let handle = spawn_restore_thread(
            Arc::clone(&self.snapshot),
            opts,
            Arc::clone(&ready),
            Arc::clone(&vmm_spawn_start),
        );
        ready.wait();
        Ok(SpawnResult {
            vm: VmProcess::Thread(handle),
            vmm_spawn_start: *vmm_spawn_start
                .get()
                .context("VMM spawn start not recorded")?,
        })
    }

    fn spawn_guests(&self, opts: &SpawnOpts, concurrency: usize) -> Result<VmBatch> {
        if concurrency == 0 {
            bail!("concurrency must be at least 1");
        }

        let ready = Arc::new(Barrier::new(concurrency + 1));
        let mut pending = Vec::with_capacity(concurrency);
        for _ in 0..concurrency {
            let vmm_spawn_start = Arc::new(OnceLock::new());
            let handle = spawn_restore_thread(
                Arc::clone(&self.snapshot),
                opts,
                Arc::clone(&ready),
                Arc::clone(&vmm_spawn_start),
            );
            pending.push((handle, vmm_spawn_start));
        }
        ready.wait();

        let spawns = pending
            .into_iter()
            .map(|(handle, vmm_spawn_start)| -> Result<SpawnResult> {
                Ok(SpawnResult {
                    vm: VmProcess::Thread(handle),
                    vmm_spawn_start: *vmm_spawn_start
                        .get()
                        .context("VMM spawn start not recorded")?,
                })
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(VmBatch { spawns })
    }
}

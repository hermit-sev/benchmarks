use std::ffi::CString;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Barrier};
use std::thread;

use anyhow::{bail, Context, Result};
use byte_unit::{Byte, Unit};
use uhyvelib::{
    params::{FileSandboxMode, NetworkMode, Output, Params},
    snapshot::{GuestSnapshotStore, RestoreOptions, Snapshot, SnapshotOptions},
    vm::{DefaultBackend, UhyveVm},
};

use super::{GuestImage, HypervisorBackend, NetworkConfig, SpawnOpts, VmOutput, VmProcess};

fn params_from_spawn_opts(opts: &SpawnOpts) -> Result<Params> {
    let network = opts.network.as_ref().map(|net| match net {
        NetworkConfig::Tap { name } => NetworkMode::Tap { name: name.clone() },
    });

    let output = if opts.capture_guest_output {
        Output::Buffer
    } else {
        Output::None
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
        ..Default::default()
    })
}

fn restore_options_from_spawn_opts(opts: &SpawnOpts) -> RestoreOptions {
    RestoreOptions {
        network: opts.network.as_ref().map(|net| match net {
            NetworkConfig::Tap { name } => NetworkMode::Tap { name: name.clone() },
        }),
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
    fn spawn(&self, opts: &SpawnOpts) -> Result<VmProcess> {
        let snapshot = Arc::clone(&self.snapshot);
        let restore = restore_options_from_spawn_opts(opts);
        let restore_ready = Arc::new(Barrier::new(2));
        let restore_ready_worker = Arc::clone(&restore_ready);
        let handle = thread::spawn(move || -> Result<VmOutput> {
            let vm = UhyveVm::<DefaultBackend>::from_snapshot(snapshot.as_ref(), restore)
                .context("restore VM from snapshot")?;
            restore_ready_worker.wait();
            let res = vm.run(None);
            anyhow::ensure!(res.code == 0, "guest failed: {:?}", res.output);
            Ok(VmOutput {
                _exit_code: res.code,
                stdout: res.output,
            })
        });

        restore_ready.wait();

        Ok(VmProcess::Thread(handle))
    }
}

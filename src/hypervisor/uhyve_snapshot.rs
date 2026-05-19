use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use anyhow::{bail, Result};
use byte_unit::{Byte, Unit};
use uhyvelib::{
    params::{FileSandboxMode, Output, Params},
    snapshot::{GuestSnapshotStore, RestoreOptions, Snapshot},
    vm::{DefaultBackend, UhyveVm},
};

use super::{GuestImage, HypervisorBackend, SpawnOpts, VmOutput, VmProcess};

fn bench_params() -> Params {
    Params {
        cpu_count: 1.try_into().unwrap(),
        memory_size: Byte::from_u64_with_unit(64, Unit::MiB)
            .unwrap()
            .try_into()
            .unwrap(),
        output: Output::Buffer,
        stats: false,
        aslr: false,
        file_isolation: FileSandboxMode::None,
        kernel_args: vec![],
        ..Default::default()
    }
}

fn capture_shared_snapshot(kernel_path: PathBuf) -> Arc<Snapshot<DefaultBackend>> {
    let store = GuestSnapshotStore::default();
    let mut params = bench_params();
    params.snapshot_store = Some(store.clone());
    let res = UhyveVm::<DefaultBackend>::new(kernel_path, params)
        .expect("snapshot capture VM")
        .run(None);
    assert_eq!(res.code, 0, "{:?}", res.output);
    Arc::new(
        store
            .take_snapshot::<DefaultBackend>()
            .expect("guest should have produced a snapshot"),
    )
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
                let snapshot = capture_shared_snapshot(app.to_path_buf());
                Ok(Self { snapshot })
            }
            GuestImage::LinuxImage(_) => bail!("uhyve does not support Linux disk images"),
            GuestImage::LinuxElf(_) => bail!("uhyve does not support linux-elf boot"),
        }
    }
}

impl HypervisorBackend for UhyveSnapshotBackend {
    fn spawn(&self, _opts: &SpawnOpts) -> Result<VmProcess> {
        let snapshot = Arc::clone(&self.snapshot);
        let handle = thread::spawn(move || -> Result<VmOutput> {
            let vm = UhyveVm::<DefaultBackend>::from_snapshot(
                snapshot.as_ref(),
                RestoreOptions::default(),
            )
            .expect("from_snapshot");
            let res = vm.run(None);
            anyhow::ensure!(res.code == 0, "guest failed: {:?}", res.output);
            Ok(VmOutput {
                exit_code: res.code,
                stdout: res.output,
            })
        });

        Ok(VmProcess::Thread(handle))
    }
}

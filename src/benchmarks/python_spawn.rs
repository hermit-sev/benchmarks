use std::path::PathBuf;

use anyhow::{bail, Result};

use crate::cli::BenchArgs;
use crate::hypervisor::{AppFolderMount, Platform, SpawnOpts};

const PYTHON_ROOT_HERMIT: &str = "images/build/python-root-hermit";
const PYTHON_ROOT_HERMIT_SNAPSHOT: &str = "images/build/python-root-hermit-snapshot";
const PYTHON_ROOT_HERMIT_PVH: &str = "images/build/python-root-hermit-pvh";
const PYTHON_HERMIT_ELF: &str = "images/build/python-root-hermit/bin/python3.11";
const PYTHON_HERMIT_SNAPSHOT_ELF: &str =
    "images/build/python-root-hermit-snapshot/bin/python3.11";
const PYTHON_HERMIT_PVH_ELF: &str = "images/build/python-root-hermit-pvh/bin/python3.11";
const PYTHON_LOADER: &str = "images/hermit-loader-x86_64";

pub fn python_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let platform = args.platform()?;
    let mut bench = args.clone();
    if uses_hermit_runtime(platform) && bench.hermit_image.is_none() {
        bench.hermit_image = default_python_hermit_image(&bench.platform);
    }

    let mut opts = bench.spawn_opts()?;
    opts.memory_mb = 1024;
    opts.capture_guest_output = true;

    match platform {
        Platform::UhyveHermit => {
            validate_hermit_tree(platform, &args.platform)?;
            opts.app_folder = Some(hermit_app_folder_mount(platform, &args.platform)?);
            opts.kernel_args = hermit_python_kernel_args();
        }
        Platform::UhyveSnapshotHermit => {
            validate_hermit_tree(platform, &args.platform)?;
            opts.app_folder = Some(hermit_app_folder_mount(platform, &args.platform)?);
            opts.kernel_args = hermit_python_kernel_args();
            // bench.py calls snapshot() when this variable is present (capture boot only).
            opts.guest_env.push("HERMIT_SNAPSHOT=1".into());
        }
        Platform::QemuHermit => {
            validate_hermit_tree(platform, &args.platform)?;
            opts.loader.get_or_insert_with(|| PathBuf::from(PYTHON_LOADER));
            opts.app_folder = Some(hermit_app_folder_mount(platform, &args.platform)?);
            opts.kernel_args = hermit_python_kernel_args();
        }
        Platform::QemuMicrovmHermit => {
            validate_hermit_tree(platform, &args.platform)?;
            opts.app_folder = Some(hermit_app_folder_mount(platform, &args.platform)?);
            opts.kernel_args = hermit_python_kernel_args();
        }
        Platform::CloudHypervisor if args.platform.contains("hermit") => {
            bail!(
                "python on cloud-hypervisor Hermit is unsupported; use uhyve-hermit or qemu-hermit"
            );
        }
        Platform::Firecracker if args.platform.contains("hermit") => {
            bail!(
                "python on firecracker Hermit is unsupported (no virtio-fs); use firecracker-linux-minimal"
            );
        }
        Platform::QemuMinimalLinux | Platform::QemuMicrovmMinimalLinux => {
            ensure_minimal_linux_kernel_args(&mut opts);
            opts.app_folder = None;
        }
        Platform::Firecracker | Platform::CloudHypervisor
            if args.platform.contains("minimal") =>
        {
            ensure_minimal_linux_kernel_args(&mut opts);
            opts.app_folder = None;
        }
        Platform::QemuDiskLinux
        | Platform::LibkrunAlmaLinux
        | Platform::QemuMicrovmDiskLinux
        | Platform::Firecracker
        | Platform::CloudHypervisor => {
            opts.kernel_args.clear();
            opts.app_folder = None;
        }
    }

    Ok(opts)
}

fn uses_hermit_runtime(platform: Platform) -> bool {
    matches!(
        platform,
        Platform::UhyveHermit
            | Platform::UhyveSnapshotHermit
            | Platform::QemuHermit
            | Platform::QemuMicrovmHermit
    )
}

fn hermit_python_kernel_args() -> Vec<String> {
    vec!["--".into(), "/python-root/bench.py".into()]
}

fn minimal_python_kernel_args() -> Vec<String> {
    vec![
        "/python-root/bin/python3.11".into(),
        "/python-root/bench.py".into(),
    ]
}

fn ensure_minimal_linux_kernel_args(opts: &mut SpawnOpts) {
    if opts.kernel_args.is_empty() {
        opts.kernel_args = minimal_python_kernel_args();
    }
}

fn hermit_app_folder_mount(platform: Platform, _platform_str: &str) -> Result<AppFolderMount> {
    let host_dir = match platform {
        Platform::UhyveSnapshotHermit => PathBuf::from(PYTHON_ROOT_HERMIT_SNAPSHOT),
        Platform::QemuMicrovmHermit => PathBuf::from(PYTHON_ROOT_HERMIT_PVH),
        _ => PathBuf::from(PYTHON_ROOT_HERMIT),
    };
    Ok(AppFolderMount {
        host_dir,
        guest_dir: "/python-root".into(),
        virtiofs_tag: Some("python-root".into()),
    })
}

fn validate_hermit_tree(platform: Platform, platform_str: &str) -> Result<()> {
    let mount = hermit_app_folder_mount(platform, platform_str)?;
    if !mount.host_dir.is_dir() {
        bail!(
            "python tree missing at {}; build with `make {}`",
            mount.host_dir.display(),
            hermit_root_make_target(platform, platform_str)
        );
    }
    Ok(())
}

fn hermit_root_make_target(platform: Platform, _platform_str: &str) -> &'static str {
    match platform {
        Platform::UhyveSnapshotHermit => "images/build/python-root-hermit-snapshot/.stamp",
        Platform::QemuMicrovmHermit => "images/build/python-root-hermit-pvh/.stamp",
        _ => "images/build/python-root-hermit/.stamp",
    }
}

pub fn default_python_hermit_image(platform: &str) -> Option<PathBuf> {
    let p = Platform::parse(platform).ok()?;
    match p {
        Platform::UhyveHermit | Platform::QemuHermit => Some(PathBuf::from(PYTHON_HERMIT_ELF)),
        Platform::UhyveSnapshotHermit => Some(PathBuf::from(PYTHON_HERMIT_SNAPSHOT_ELF)),
        Platform::QemuMicrovmHermit => Some(PathBuf::from(PYTHON_HERMIT_PVH_ELF)),
        _ => None,
    }
}

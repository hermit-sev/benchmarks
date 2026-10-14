use anyhow::{bail, Result};

use crate::cli::BenchArgs;
use crate::criterion_runner;
use crate::hypervisor::{from_platform, Platform, SpawnOpts};
use crate::result::BenchmarkResult;

use super::Benchmark;

pub struct PythonRoundtrip;

impl Benchmark for PythonRoundtrip {
    fn slug() -> &'static str {
        "python"
    }

    fn run(args: &BenchArgs) -> Result<BenchmarkResult> {
        if args.concurrency != 1 {
            bail!("python benchmark only supports --concurrency 1");
        }

        let platform = args.platform()?;
        let opts = python_spawn_opts(args)?;
        let backend = from_platform(platform, &opts)?;

        let name = Self::criterion_name(&args.platform, None);
        let samples = criterion_runner::measure_time(&name, args.iterations, || {
            Ok({
                let spawned = backend.spawn_guest(&opts)?;
                let output = spawned.vm.wait()?;
                assert!(
                    output
                        .stdout
                        .as_ref()
                        .unwrap()
                        .contains("Workload, Duration (s), Operations"),
                    "output: {}",
                    output.stdout.unwrap()
                );
                spawned.vmm_spawn_start.elapsed()
            })
        })?;

        Ok(Self::into_result(
            args.platform.clone(),
            "seconds",
            args.iterations,
            samples,
            None,
        ))
    }
}

pub(super) fn python_spawn_opts(args: &BenchArgs) -> Result<SpawnOpts> {
    let platform = args.platform()?;
    let mut opts = args.spawn_opts()?;
    opts.capture_guest_output = true;

    match platform {
        Platform::UhyveHermit | Platform::QemuHermit | Platform::QemuMicrovmHermit => {
            opts.kernel_args = hermit_python_kernel_args();
        }
        Platform::UhyveSnapshotHermit => {
            opts.kernel_args = hermit_python_kernel_args();
            opts.guest_env.push("HERMIT_SNAPSHOT=1".into());
        }
        Platform::CloudHypervisor | Platform::Firecracker if args.platform.contains("hermit") => {
            bail!(
                "python on firecracker/cloud-hypervisor Hermit is unsupported; \
                 use uhyve-hermit, qemu-hermit, or firecracker-linux-minimal"
            );
        }
        Platform::QemuMinimalLinux
        | Platform::QemuMicrovmMinimalLinux
        | Platform::Firecracker
        | Platform::CloudHypervisor => {
            if matches!(
                platform,
                Platform::QemuMinimalLinux | Platform::QemuMicrovmMinimalLinux
            ) || args.platform.contains("minimal")
            {
                opts.kernel_args = minimal_python_kernel_args();
            } else {
                opts.kernel_args.clear();
            }
            opts.app_folder = None;
        }
        Platform::QemuDiskLinux | Platform::LibkrunAlmaLinux | Platform::QemuMicrovmDiskLinux => {
            opts.kernel_args.clear();
            opts.app_folder = None;
        }
        other => bail!("python: unsupported platform {other:?}"),
    }

    Ok(opts)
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

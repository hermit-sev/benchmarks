use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::hypervisor::NetworkConfig;

use super::{
    linux_setenv_tokens, minimal_linux_boot_args, tap_mac, GuestImage, HypervisorBackend,
    SpawnOpts, SpawnResult, vm_process,
};

#[derive(Debug)]
pub struct FirecrackerBackend {
    hypervisor_bin: PathBuf,
}

impl FirecrackerBackend {
    pub fn new(opts: &SpawnOpts) -> Result<Self> {
        let hypervisor_bin = opts
            .hypervisor_bin
            .clone()
            .context("--hypervisor-bin is required for firecracker")?;
        Ok(Self { hypervisor_bin })
    }

    fn vm_config(opts: &SpawnOpts) -> Result<VmConfig> {
        let (kernel, initrd, drives, boot_args) = match &opts.guest {
            GuestImage::HermitImage(path) => {
                if opts.app_folder.is_some() {
                    bail!(
                        "firecracker Hermit has no virtio-fs"
                    );
                }
                (path.clone(), None, None, format!("{} keep", opts.hermit_kernel_args().join(" ")))
            }
            GuestImage::KernelAndInitrd { kernel, initramfs } => (
                kernel.clone(),
                initramfs.clone(),
                None,
                format!("{} noapic noapictimer nosmp swiotlb=512 acpi=off i8042.noaux i8042.nopnp i8042.dumbkbd i8042.nomux", minimal_linux_boot_args(opts)),
            ),
            GuestImage::LinuxImage {
                disk,
                kernel,
                initramfs,
            } => {
                let kernel = kernel
                    .clone()
                    .context("--kernel is required for firecracker Linux disk boot")?;
                if disk.extension().and_then(|e| e.to_str()) == Some("qcow2") {
                    bail!(
                        "firecracker does not support qcow2 disks; convert {} to raw first",
                        disk.display()
                    );
                }
                let drives = vec![Drive {
                    drive_id: "rootfs".to_string(),
                    path_on_host: disk.to_string_lossy().into_owned(),
                    // When `is_root_device` is true, firecracker appends `root=/dev/vda` (or `root=PARTUUID=...`) to the kernel cmdline,
                    // which would override the partition-specific `root=` we set below
                    is_root_device: false,
                    is_read_only: true,
                }];
                // The root partition is image-specific; vda4 matches the AlmaLinux 10
                // GenericCloud layout (vda1=BIOS boot, vda2=EFI, vda3=/boot, vda4=/).
                let mut boot_args =
                    "console=ttyS0 reboot=k panic=1 root=/dev/vda4 ro systemd.volatile=overlay selinux=0"
                        .to_string();
                for token in linux_setenv_tokens(opts)? {
                    boot_args.push(' ');
                    boot_args.push_str(&token);
                }
                // Force NIC naming to `eth0` so the systemd service's
                // hardcoded `ip link set eth0 …` matches the real device.
                if opts.network.is_some() {
                    boot_args.push_str(" net.ifnames=0");
                }
                (kernel, initramfs.clone(), Some(drives), boot_args)
            }
        };

        let sev_config =
            opts.loader.as_ref().zip(opts.kernel_hash.as_ref())
            .filter(|_| opts.sev)
            .map(|(loader, hash)| SEVConfig {
                firmware_path: loader.clone(),
                policy: 5,
                kernel_hash_path: hash.clone(),
                initrd_hash_path: opts.initrd_hash.clone(),
            });

        if opts.sev && sev_config.is_none() {
            bail!("--loader and --kernel-hash are required when running firecracker with SEV");
        }

        let network_interfaces = if let Some(network) = &opts.network {
            match network {
                NetworkConfig::Tap { name } => {
                    let guest_mac = tap_mac(name)?;
                    Some(vec![NetworkInterface {
                        iface_id: name.clone(),
                        host_dev_name: name.clone(),
                        guest_mac: Some(guest_mac),
                    }])
                }
            }
        } else {
            None
        };

        Ok(VmConfig {
            boot_source: BootSource {
                kernel_image_path: kernel.to_string_lossy().into_owned(),
                initrd_path: initrd.as_ref().map(|p| p.to_string_lossy().into_owned()),
                boot_args,
            },
            drives: drives.unwrap_or_default(),
            machine_config: MachineConfiguration {
                vcpu_count: opts.nr_cpus,
                mem_size_mib: opts.memory_mb,
                smt: false,
                huge_pages: "None".into(),
                track_dirty_pages: false
            },
            sev_config,
            network_interfaces,

            mmds_config: None,
            metrics: None,
            balloon: None,
            vsock: None,
            logger: None,
        })
    }
}

impl HypervisorBackend for FirecrackerBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let dir = tempfile::Builder::new()
            .prefix("firecracker-vm-")
            .tempdir()
            .context("create firecracker tempdir")?;
        let config_path = dir.path().join("config.json");
        let work_dir = dir.keep();

        let config = Self::vm_config(opts)?;
        let json =
            serde_json::to_string_pretty(&config).context("serialize firecracker vm config")?;
        fs::write(&config_path, json).context("write firecracker vm config")?;

        let (_log_file, log_path) = tempfile::Builder::new()
            .prefix("firecracker-")
            .suffix(".log")
            .tempfile_in(&work_dir)
            .context("create firecracker log file")?
            .keep()
            .map_err(|e| anyhow::anyhow!("keep firecracker log file: {e}"))?;

        let mut cmd = Command::new(&self.hypervisor_bin);
        cmd.arg("--no-api")
            .arg("--config-file")
            .arg(&config_path)
            .arg("--log-path")
            .arg(&log_path)
            .arg("--boot-timer")
            .arg("--enable-pci")
            .arg("--no-seccomp");

        if opts.capture_guest_output {
            cmd.stdout(Stdio::piped());
        } else {
            cmd.stdout(Stdio::null());
        }
        cmd.stderr(Stdio::null()); // A regular shutdown produces an error message in firecracer -> ignore stderr

        println!("CMD: {:?}", cmd);

        let vmm_spawn_start = Instant::now();
        let child = cmd.spawn().with_context(|| {
            format!(
                "spawn {} with config {}",
                self.hypervisor_bin.display(),
                config_path.display()
            )
        })?;

        Ok(SpawnResult {
            vm: vm_process(child),
            vmm_spawn_start,
        })
    }
}

#[derive(Serialize, Debug)]
struct VmConfig {
    #[serde(rename = "boot-source")]
    boot_source: BootSource,
    drives: Vec<Drive>,
    #[serde(rename = "machine-config")]
    machine_config: MachineConfiguration,
    #[serde(rename = "network-interfaces", skip_serializing_if = "Option::is_none")]
    network_interfaces: Option<Vec<NetworkInterface>>,
    #[serde(rename = "sev-config")]
    sev_config: Option<SEVConfig>,

    vsock: Option<()>,
    logger: Option<()>,
    metrics: Option<()>,
    balloon: Option<()>,
    #[serde(rename = "mmds-config")]
    mmds_config: Option<()>,
}

#[derive(Serialize, Debug)]
struct SEVConfig {
    firmware_path: PathBuf,
    kernel_hash_path: PathBuf,
    initrd_hash_path: Option<PathBuf>,
    policy: u64
}

#[derive(Serialize, Debug)]
struct BootSource {
    kernel_image_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    initrd_path: Option<String>,
    boot_args: String,
}

#[derive(Serialize, Debug)]
struct Drive {
    drive_id: String,
    path_on_host: String,
    is_root_device: bool,
    is_read_only: bool,
}

#[derive(Serialize, Debug)]
struct MachineConfiguration {
    vcpu_count: usize,
    mem_size_mib: u32,
    smt: bool,
    track_dirty_pages: bool,
    huge_pages: String
}

#[derive(Serialize, Debug)]
struct NetworkInterface {
    iface_id: String,
    host_dev_name: String,
    guest_mac: Option<String>,
}

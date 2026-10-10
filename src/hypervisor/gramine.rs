use super::{
    spawn_vm,
    virtiofsd::{self},
    GuestImage, HypervisorBackend, SpawnOpts, SpawnResult,
};
use crate::hypervisor::AppFolderMount;
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::time::UNIX_EPOCH;
use std::{env, fmt};

pub struct GramineQemuBackend {
    virtiofsd: virtiofsd::SharedVirtiofsd,
    gramine_dir: PathBuf,
}

impl fmt::Debug for GramineQemuBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GramineQemuBackend").finish()
    }
}

fn split_app_path(app_path: &PathBuf) -> Result<(String, String)> {
    Ok((
        app_path
            .parent()
            .context("executable directory")?
            .canonicalize()
            .context("cannot make path executable directory absolute")?
            .to_string_lossy()
            .to_string(),
        app_path
            .file_name()
            .context("executable filename")?
            .to_string_lossy()
            .to_string(),
    ))
}

impl GramineQemuBackend {
    pub fn new(opts: &SpawnOpts) -> Result<Self> {
        let gramine_dir = opts
            .loader
            .clone()
            .context("loader must provide gramine directory")?;
        let me = Self {
            virtiofsd: virtiofsd::SharedVirtiofsd::new(),
            gramine_dir,
        };

        me.write_manifest(opts)?;
        Ok(me)
    }

    fn qemu_args(&self, opts: &SpawnOpts) -> Vec<String> {
        let tdshim_path = self
            .gramine_dir
            .join(PathBuf::from("lib/x86_64-linux-gnu/gramine/tdx/tdshim-pal"));
        let tdshim_path = tdshim_path.to_string_lossy().to_string();
        let unix_time = UNIX_EPOCH.elapsed().unwrap().as_secs();

        let GuestImage::GramineBinary(executable_path) = opts.guest.clone() else {
            panic!("invalid guest type (not gramine)")
        };
        let (cwd, application) = split_app_path(&executable_path).expect("split_app path");

        /* [/home/lvialar/hermit-benches-old/toolkit/runners/gramine/output/bin/gramine-tdx] > qemu -cpu host,host-phys-bits,-kvm-steal-time,pmu=off,+tsc-deadline,+invtsc -m 1024M -smp 1 -enable-kvm -vga none -display none -no-reboot -monitor none -object memory-backend-memfd,id=mem,size=1024M -M memory-backend=mem,hpet=off -M q35,kernel_irqchip=split,confidential-guest-support=tdx -object tdx-guest,id=tdx -device virtio-serial,iommu_platform=off,romfile= -chardev stdio,id=virtioconsole0 -device virtconsole,chardev=virtioconsole0 -chardev socket,path=/tmp/gramine_vhostfs_10,id=vhostfs -device vhost-user-fs-pci,iommu_platform=off,queue-size=1024,chardev=vhostfs,tag=graminefs -device vhost-vsock-pci,iommu_platform=off,guest-cid=10,id=vsockdev -bios /home/lvialar/hermit-benches-old/toolkit/runners/gramine/output/lib/x86_64-linux-gnu/gramine/tdx/tdshim-pal -fw_cfg name=opt/gramine/pwd,string=/home/lvialar/hermit-benches-old/boottime -fw_cfg name=opt/gramine/args,string=-gramine-args init "boottime-GRAMINE"  -gramine-args-end -fw_cfg name=opt/gramine/envs,string=-gramine-envs "PKG_CONFIG_PATH=:/home/lvialar/hermit-benches-old/toolkit/runners/gramine/output/lib/x86_64-linux-gnu/pkgconfig" "GRAMINE_MANIFEST=boottime-GRAMINE.manifest" "PWD=/home/lvialar/hermit-benches-old/boottime" "PYTHONPATH=:/home/lvialar/hermit-benches-old/toolkit/runners/gramine/output" "SHLVL=0" "GRAMINE_CPU_NUM=1" "GRAMINE_RAM_SIZE=1024M" "_=/usr/bin/python3" "LC_CTYPE=C.UTF-8"  -gramine-envs-end -fw_cfg name=opt/gramine/unixtime_s,string=1790784781 */

        let env_variables: Vec<(&str, String)> = vec![
            ("PWD", cwd.clone()),
            // Looks like we don't need anything else
        ];
        let env_variables = env_variables
            .iter()
            .map(|(a, b)| format!("{a}=\"{b}\""))
            .collect::<Vec<String>>()
            .join(" ");

        let mut args = vec![
            "-cpu".into(),
            "host,host-phys-bits,-kvm-steal-time,pmu=off,+tsc-deadline,+invtsc".into(),
            "-m".into(),
            format!("{}M", opts.memory_mb),
            "-smp".into(),
            opts.nr_cpus.to_string(),
            "-enable-kvm".into(),
            "-vga".into(),
            "none".into(),
            "-display".into(),
            "none".into(),
            "-no-reboot".into(),
            "-monitor".into(),
            "none".into(),
            "-object".into(),
            format!("memory-backend-memfd,id=memfd,size={}M", opts.memory_mb),
            "-M".into(),
            "memory-backend=memfd,hpet=off".into(),
            "-M".into(),
            "q35,kernel_irqchip=split,confidential-guest-support=tdx".into(),
            "-object".into(),
            "tdx-guest,id=tdx".into(),
            "-bios".into(),
            tdshim_path,
            "-device".into(),
            "virtio-serial,iommu_platform=off,romfile=".into(),
            "-chardev".into(),
            "stdio,id=virtioconsole0".into(),
            "-device".into(),
            "virtconsole,chardev=virtioconsole0".into(),
            "-device".into(),
            "vhost-vsock-pci,iommu_platform=off,guest-cid=10,id=vsockdev".into(),
            "-fw_cfg".into(),
            format!("name=opt/gramine/pwd,string={cwd}"),
            "-fw_cfg".into(),
            format!(
                "name=opt/gramine/args,string=-gramine-args init {application} -gramine-args-end"
            ),
            "-fw_cfg".into(),
            format!("name=opt/gramine/envs,string=-gramine-envs {env_variables} -gramine-envs-end"),
            "-fw_cfg".into(),
            format!("name=opt/gramine/unixtime_s,string={unix_time}"),
            /*
                -fw_cfg name=opt/gramine/pwd,string="$PWD" \
            -fw_cfg name=opt/gramine/args,string="$GRAMINE_ARGS" \
            -fw_cfg name=opt/gramine/envs,string="$GRAMINE_ENVS" \
            -fw_cfg name=opt/gramine/unixtime_s,string="$EPOCHSECONDS")
                 */
        ];

        self.virtiofsd
            .append_qemu_pci(
                &mut args,
                &AppFolderMount {
                    guest_dir: "/".to_string(),
                    virtiofs_tag: Some("gramine-rootfs".to_string()),
                    host_dir: "/".parse().unwrap(),
                },
                "graminefs",
                0,
            )
            .unwrap();

        args
    }

    pub fn write_manifest(&self, opts: &SpawnOpts) -> Result<()> {
        let gramine_abs_path = self
            .gramine_dir
            .canonicalize()?
            .to_string_lossy()
            .to_string();

        let GuestImage::GramineBinary(executable_path) = opts.guest.clone() else {
            bail!("invalid guest type (not gramine)")
        };

        let (directory, filename) = split_app_path(&executable_path)?;
        let manifest_path = executable_path.with_added_extension("manifest");

        let entrypoint = executable_path
            .canonicalize()?
            .to_string_lossy()
            .to_string();

        let memory_size = opts.memory_mb.min(1024);

        let manifest = format!(
            r#"[libos]
entrypoint = "{entrypoint}"

[loader]
log_level = "debug"
argv = ["{filename}", ""]
entrypoint = "file:{gramine_abs_path}/lib/x86_64-linux-gnu/gramine/libsysdb.so"

[loader.env]
LD_LIBRARY_PATH = "/lib:/lib/x86_64-linux-gnu"

[sys]
enable_sigterm_injection = true

[sgx]
debug = true
edmm_enable = false
enclave_size = "{memory_size}M"
max_threads = 3
isvprodid = 0
isvsvn = 0
remote_attestation = "none"
enable_stats = false
use_exinfo = false
allowed_files = ["file:/lib/", "file:/lib64/", "file:/lib/x86_64-linux-gnu/", "file:{directory}"]

[sgx.cpu_features]
avx = "unspecified"
avx512 = "unspecified"
amx = "unspecified"
mpx = "disabled"
pkru = "disabled"

[[fs.mounts]]
path = "/tmp"
type = "tmpfs"

[[fs.mounts]]
path = "/dev/shm"
type = "tmpfs"

[[fs.mounts]]
path = "/lib"
uri = "file:{gramine_abs_path}/lib/x86_64-linux-gnu/gramine/runtime/glibc"

[[fs.mounts]]
path = "/lib64"
uri = "file:/lib64"

[[fs.mounts]]
path = "/lib/x86_64-linux-gnu"
uri = "file:/lib/x86_64-linux-gnu"

[[fs.mounts]]
path = "{directory}"
uri = "file:{directory}"

[[sgx.trusted_files]]
uri = "file:{gramine_abs_path}/lib/x86_64-linux-gnu/gramine/runtime/glibc/"

[[sgx.trusted_files]]
uri = "file:/lib64/"

[[sgx.trusted_files]]
uri = "file:/lib/x86_64-linux-gnu/"

[[sgx.trusted_files]]
uri = "file:{directory}/"

[[sgx.trusted_files]]
uri = "file:{gramine_abs_path}/lib/x86_64-linux-gnu/gramine/libsysdb.so"
"#
        );

        let mut fd = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&manifest_path)
            .context("open gramine manifest")?;
        fd.write_all(manifest.as_bytes())
            .context("write gramine manifest")?;

        // Sign the TDX manifest
        //
        // gramine_sgx_sign = os.path.join(GRAMINE_PATH_BUILD, "bin", "gramine-sgx-sign")
        // run([gramine_sgx_sign, "--manifest", manifest_path, "--output", tdx_manifest_path], env=gramine_env());

        let sign_binary = self
            .gramine_dir
            .join("bin/gramine-sgx-sign".parse::<PathBuf>().unwrap());
        let output_manifest = manifest_path.with_added_extension("tdx");
        let mut sign_command = Command::new(sign_binary);
        sign_command.args(&[
            "--manifest",
            manifest_path.to_str().unwrap(),
            "--output",
            output_manifest.to_str().unwrap(),
            "--libpal",
            format!(
                "{}/lib/x86_64-linux-gnu/gramine/sgx/libpal.so",
                self.gramine_dir.to_str().unwrap()
            )
            .as_str(),
        ]);

        /*

        pkg_config_path = os.getenv("PKG_CONFIG_PATH") or ""
        python_path = os.getenv("PYTHONPATH") or ""
        python_version = f"{sys.version_info.major}.{sys.version_info.minor}"
        return {
            "PKG_CONFIG_PATH": f"{pkg_config_path}:{GRAMINE_PATH_BUILD}/lib/x86_64-linux-gnu/pkgconfig",
            "PYTHONPATH": f"{python_path}:{GRAMINE_PATH_BUILD}",
        }
             */
        let pkg_config = format!(
            "{}:{}/lib/x86_64-linux-gnu/pkgconfig",
            env::var("PKG_CONFIG_PATH").unwrap_or_default(),
            self.gramine_dir.to_str().unwrap()
        );
        let python_path = format!(
            "{}:{}/lib/python3.12/site-packages/",
            env::var("PYTHONPATH").unwrap_or_default(),
            self.gramine_dir.to_str().unwrap()
        );
        sign_command.env("PYTHONPATH", python_path);
        sign_command.env("PKG_CONFIG_PATH", pkg_config);

        sign_command.stdout(Stdio::piped());
        println!("cmd: {sign_command:?}");

        let result = sign_command.output().context("sign TDX manifest")?;

        if !result.status.success() {
            eprintln!(
                "gramine-sgx-sign returned non-zero exit code {}.\nSTDIO:\n{}\nSTDERR:\n{}",
                result.status.code().unwrap_or_default(),
                String::from_utf8(result.stdout)?,
                String::from_utf8(result.stderr)?
            );
            bail!(
                "gramine-sgx-sign returned non-zero exit code {}",
                result.status.code().unwrap_or_default()
            );
        }

        Ok(())
    }
}

impl HypervisorBackend for GramineQemuBackend {
    fn spawn(&self, opts: &SpawnOpts) -> Result<SpawnResult> {
        let mut opts = opts.clone();
        if opts.memory_mb < 1024 {
            eprintln!("[warn] bumping memory to 1024");
            opts.memory_mb = 1024;
        }

        let args = self.qemu_args(&opts);

        let args = args;
        spawn_qemu(&args, opts.capture_guest_output)
    }
}

fn spawn_qemu(args: &[String], capture_guest_output: bool) -> Result<SpawnResult> {
    let mut cmd = Command::new("qemu-system-x86_64");
    cmd.args(args);
    spawn_vm(cmd, capture_guest_output)
}

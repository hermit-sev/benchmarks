use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use tempfile::TempDir;

use super::AppFolderMount;

const SOCKET_READY_TIMEOUT: Duration = Duration::from_secs(5);

const VIRTIOFSD_CANDIDATES: &[&str] =
    &["virtiofsd", "/usr/bin/virtiofsd", "/usr/libexec/virtiofsd"];

/// Keeps the virtiofsd socket directory alive until the guest exits.
pub struct VirtiofsdCleanup {
    pub(crate) child: Child,
    _dir: TempDir,
}

#[derive(Debug)]
pub(crate) struct VirtiofsdSession {
    _dir: TempDir,
    socket_path: PathBuf,
    child: Child,
}

impl VirtiofsdSession {
    pub fn start(mount: &AppFolderMount) -> Result<Self> {
        let host_dir = mount
            .host_dir
            .canonicalize()
            .with_context(|| format!("canonicalize {}", mount.host_dir.display()))?;
        if !host_dir.is_dir() {
            bail!(
                "app folder host path is not a directory: {}",
                host_dir.display()
            );
        }

        let dir = tempfile::Builder::new()
            .prefix("hyperbench-virtiofsd-")
            .tempdir()
            .context("create virtiofsd socket directory")?;
        let socket_path = dir.path().join("sock");

        let binary = VIRTIOFSD_CANDIDATES
            .iter()
            .find(|p| {
                Path::new(p).is_absolute() && Path::new(p).exists()
                    || Command::new("sh")
                        .arg("-c")
                        .arg(format!("command -v {p}"))
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .is_some()
            })
            .copied()
            .unwrap_or(VIRTIOFSD_CANDIDATES[1]);

        let mut child = Command::new(binary)
            .arg(format!("--socket-path={}", socket_path.display()))
            .arg(format!("--shared-dir={}", host_dir.display()))
            .arg("--announce-submounts")
            .arg("--sandbox")
            .arg("none")
            .arg("--seccomp")
            .arg("none")
            .arg("--inode-file-handles=never")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("spawn {binary} for {}", host_dir.display()))?;

        wait_for_socket(&mut child, &socket_path)?;

        Ok(Self {
            _dir: dir,
            socket_path,
            child,
        })
    }

    pub fn into_cleanup(self) -> VirtiofsdCleanup {
        VirtiofsdCleanup {
            child: self.child,
            _dir: self._dir,
        }
    }

    pub fn append_qemu_pci(&self, args: &mut Vec<String>, tag: &str, memory_mb: u32) {
        Self::append_shared_memory(args, memory_mb);
        args.push("-chardev".into());
        args.push(format!(
            "socket,id=char0,path={}",
            self.socket_path.display()
        ));
        args.push("-device".into());
        args.push(format!(
            "vhost-user-fs-pci,queue-size=1024,packed=on,chardev=char0,tag={tag}"
        ));
    }

    pub fn append_qemu_mmio(&self, args: &mut Vec<String>, tag: &str, memory_mb: u32) {
        Self::append_shared_memory(args, memory_mb);
        args.push("-global".into());
        args.push("virtio-mmio.force-legacy=off".into());
        args.push("-chardev".into());
        args.push(format!(
            "socket,id=char0,path={}",
            self.socket_path.display()
        ));
        args.push("-device".into());
        args.push(format!(
            "vhost-user-fs-device,queue-size=1024,packed=on,chardev=char0,tag={tag}"
        ));
    }

    pub fn cloud_hypervisor_fs_arg(&self, tag: &str) -> String {
        format!(
            "tag={tag},socket={},num_queues=1,queue_size=1024",
            self.socket_path.display()
        )
    }

    fn append_shared_memory(args: &mut Vec<String>, memory_mb: u32) {
        args.push("-object".into());
        args.push(format!(
            "memory-backend-file,id=mem,size={memory_mb}M,mem-path=/dev/shm,share=on"
        ));
        args.push("-numa".into());
        args.push("node,memdev=mem".into());
    }
}

fn wait_for_socket(child: &mut Child, socket_path: &Path) -> Result<()> {
    let deadline = Instant::now() + SOCKET_READY_TIMEOUT;
    while Instant::now() < deadline {
        if socket_path.exists() {
            return Ok(());
        }
        if let Some(status) = child.try_wait().context("poll virtiofsd")? {
            bail!(
                "virtiofsd exited with {} before creating {}",
                status,
                socket_path.display()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    bail!(
        "virtiofsd did not create {} within {:?}",
        socket_path.display(),
        SOCKET_READY_TIMEOUT
    );
}

pub fn virtiofs_tag(mount: &AppFolderMount) -> Result<&str> {
    mount
        .virtiofs_tag
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("virtiofs_tag is required for virtio-fs spawn"))
}

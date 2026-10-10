use std::collections::hash_map::DefaultHasher;
use std::ffi::CString;
use std::fmt;
use std::fs;
use std::hash::{Hash, Hasher};
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use tempfile::TempDir;

use super::{kill_on_parent_death, AppFolderMount};

const SOCKET_READY_TIMEOUT: Duration = Duration::from_secs(5);

const VIRTIOFSD_CANDIDATES: &[&str] =
    &["virtiofsd", "/usr/bin/virtiofsd", "/usr/libexec/virtiofsd"];

/// Lazily started virtiofsd, reused across sequential guest spawns on the same backend.
pub struct SharedVirtiofsd {
    inner: Mutex<Option<ActiveSession>>,
}

struct ActiveSession {
    host_dir: PathBuf,
    session: VirtiofsdSession,
}

impl SharedVirtiofsd {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub fn append_qemu_pci(
        &self,
        args: &mut Vec<String>,
        mount: &AppFolderMount,
        tag: &str,
        memory_mb: u32,
    ) -> Result<()> {
        self.with_session(mount, |session| {
            session.append_qemu_pci(args, tag, memory_mb)
        })
    }

    pub fn append_qemu_mmio(
        &self,
        args: &mut Vec<String>,
        mount: &AppFolderMount,
        tag: &str,
        memory_mb: u32,
    ) -> Result<()> {
        self.with_session(mount, |session| {
            session.append_qemu_mmio(args, tag, memory_mb)
        })
    }

    pub fn append_cloud_hypervisor_fs(
        &self,
        args: &mut Vec<String>,
        mount: &AppFolderMount,
        tag: &str,
    ) -> Result<()> {
        self.with_session(mount, |session| {
            args.push("--fs".into());
            args.push(session.cloud_hypervisor_fs_arg(tag));
        })
    }

    fn with_session<R>(
        &self,
        mount: &AppFolderMount,
        f: impl FnOnce(&VirtiofsdSession) -> R,
    ) -> Result<R> {
        let host_dir = mount
            .host_dir
            .canonicalize()
            .with_context(|| format!("canonicalize {}", mount.host_dir.display()))?;

        let mut guard = self.inner.lock().expect("SharedVirtiofsd poisoned");
        let restart = match guard.as_mut() {
            None => true,
            Some(active) if active.host_dir != host_dir => true,
            Some(active) => !active.session.is_alive(),
        };
        if restart {
            if let Some(mut active) = guard.take() {
                active.session.kill();
            }
            *guard = Some(ActiveSession {
                host_dir,
                session: VirtiofsdSession::start(mount)?,
            });
        }

        Ok(f(&guard.as_ref().expect("virtiofsd session").session))
    }
}

impl Drop for SharedVirtiofsd {
    fn drop(&mut self) {
        if let Some(mut active) = self.inner.lock().expect("SharedVirtiofsd poisoned").take() {
            active.session.kill();
        }
    }
}

impl fmt::Debug for SharedVirtiofsd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedVirtiofsd").finish_non_exhaustive()
    }
}

struct VirtiofsdSession {
    _dir: TempDir,
    socket_path: PathBuf,
    child: Child,
}

impl VirtiofsdSession {
    fn start(mount: &AppFolderMount) -> Result<Self> {
        let shared_dir = prepare_shared_dir(&mount.host_dir)?;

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

        let mut cmd = Command::new(binary);
        kill_on_parent_death(&mut cmd);
        let mut child = cmd
            .arg(format!("--socket-path={}", socket_path.display()))
            .arg(format!("--shared-dir={}", shared_dir.display()))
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
            .with_context(|| format!("spawn {binary} for {}", shared_dir.display()))?;

        wait_for_socket(&mut child, &socket_path)?;

        Ok(Self {
            _dir: dir,
            socket_path,
            child,
        })
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn is_alive(&mut self) -> bool {
        match self.child.try_wait() {
            Ok(Some(_)) => false,
            Ok(None) => self.socket_path.exists(),
            Err(_) => false,
        }
    }

    fn append_qemu_pci(&self, args: &mut Vec<String>, tag: &str, memory_mb: u32) {
        let mmu = if memory_mb > 0 {
            Self::append_shared_memory(args, memory_mb);
            String::new()
        } else {
            ",iommu_platform=off".to_string()
        };

        args.push("-chardev".into());
        args.push(format!(
            "socket,id=char0,path={}",
            self.socket_path.display()
        ));
        args.push("-device".into());
        args.push(format!(
            "vhost-user-fs-pci,queue-size=1024,packed=on,chardev=char0,tag={tag}{mmu}"
        ));
    }

    fn append_qemu_mmio(&self, args: &mut Vec<String>, tag: &str, memory_mb: u32) {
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

    fn cloud_hypervisor_fs_arg(&self, tag: &str) -> String {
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

/// On network-backed host trees, stage a local copy for virtiofsd.
fn prepare_shared_dir(host_dir: &Path) -> Result<PathBuf> {
    let host_dir = host_dir
        .canonicalize()
        .with_context(|| format!("canonicalize {}", host_dir.display()))?;
    if !host_dir.is_dir() {
        bail!(
            "app folder host path is not a directory: {}",
            host_dir.display()
        );
    }

    if !is_network_filesystem(&host_dir) {
        return Ok(host_dir);
    }

    let stamp = tree_stamp(&host_dir)?;
    let cache = cache_dir(&host_dir);
    let marker = cache.join(".hyperbench-stamp");
    let stamp_bytes = stamp_nanos(stamp).to_le_bytes().to_vec();

    let cache_ok = cache.is_dir()
        && fs::read(&marker)
            .ok()
            .is_some_and(|bytes| bytes == stamp_bytes);

    if !cache_ok {
        if cache.exists() {
            fs::remove_dir_all(&cache)
                .with_context(|| format!("remove stale virtio-fs cache {}", cache.display()))?;
        }
        if let Some(parent) = cache.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("create virtio-fs cache parent {}", parent.display()))?;
        }
        tar_copy_tree(&host_dir, &cache)?;
        fs::write(&marker, stamp_bytes).with_context(|| format!("write {}", marker.display()))?;
    }

    Ok(cache)
}

#[cfg(target_os = "linux")]
fn is_network_filesystem(path: &Path) -> bool {
    const NFS_SUPER_MAGIC: u64 = 0x6969;
    const LUSTRE_SUPER_MAGIC: u64 = 0x0BD00BD0;
    const CIFS_SUPER_MAGIC: u64 = 0xFF534D42;
    const CEPH_SUPER_MAGIC: u64 = 0x00C36400;

    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return false;
    }
    matches!(
        unsafe { stat.assume_init().f_type as u64 },
        NFS_SUPER_MAGIC | LUSTRE_SUPER_MAGIC | CIFS_SUPER_MAGIC | CEPH_SUPER_MAGIC
    )
}

#[cfg(not(target_os = "linux"))]
fn is_network_filesystem(_path: &Path) -> bool {
    false
}

fn cache_dir(host_dir: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    host_dir.hash(&mut hasher);
    std::env::temp_dir()
        .join("hyperbench-virtiofs")
        .join(format!("{:016x}", hasher.finish()))
}

fn tree_stamp(host_dir: &Path) -> Result<SystemTime> {
    let stamp = host_dir.join(".tree.stamp");
    let path = if stamp.is_file() {
        stamp
    } else {
        host_dir.to_path_buf()
    };
    fs::metadata(&path)
        .with_context(|| format!("stat {}", path.display()))?
        .modified()
        .context("mtime for app folder tree")
}

fn stamp_nanos(stamp: SystemTime) -> u128 {
    stamp
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("tree stamp before unix epoch")
        .as_nanos()
}

fn tar_copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst).with_context(|| format!("create {}", dst.display()))?;
    let mut pack = Command::new("tar")
        .arg("-C")
        .arg(src)
        .args(["-cf", "-", "."])
        .stdout(Stdio::piped())
        .spawn()
        .context("spawn tar for virtio-fs staging")?;
    let stdout = pack.stdout.take().context("tar pack stdout")?;
    let extract = Command::new("tar")
        .arg("-C")
        .arg(dst)
        .args(["-xf", "-"])
        .stdin(stdout)
        .status()
        .context("spawn tar extract for virtio-fs staging")?;
    let pack_status = pack.wait().context("wait tar pack for virtio-fs staging")?;
    if !pack_status.success() || !extract.success() {
        bail!("failed to stage {} for virtio-fs", src.display());
    }
    Ok(())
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

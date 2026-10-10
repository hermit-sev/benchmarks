//! Helpers for initrd-based minimal Linux guests (PID 1, no userspace init system).

use std::ffi::CString;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr;
use std::str::FromStr;
use std::time::Duration;

use libc::{c_char, c_int, c_ushort, ifreq, in_addr, sockaddr, sockaddr_in, AF_INET, IFF_UP, RTF_GATEWAY, RTF_UP, SIOCGIFFLAGS, SIOCADDRT, SIOCSIFADDR, SIOCSIFFLAGS, SIOCSIFNETMASK, SOCK_DGRAM};
#[cfg(feature = "modules-load")]
use libc::O_RDONLY;
#[cfg(feature = "modules-load")]
use syscalls::{syscall, Sysno, Errno};

static PROC_MOUNTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const IFACE: &str = "eth0";
const GATEWAY: Ipv4Addr = Ipv4Addr::new(10, 0, 5, 2);
const PREFIX_LEN: u8 = 24;

/// Mount procfs, create `/dev/null` and bring up the guest NIC when `ARG1=<addr>` is on the kernel cmdline.
pub fn prepare() -> io::Result<()> {
    ensure_procfs()?;
    ensure_dev_null()?;
    redirect_output_to_kmsg()?;

    #[cfg(feature = "modules-load")]
    load_modules();

    let Some(ip) = cmdline_value("ARG1=") else {
        return Ok(());
    };
    let ip = Ipv4Addr::from_str(&ip).map_err(|e| {
        io::Error::new(io::ErrorKind::InvalidInput, format!("invalid ARG1: {e}"))
    })?;
    println!("[minimal-linux] bringing up network for {ip}/{PREFIX_LEN}");
    bring_up_network(ip)
}

#[cfg(feature = "modules-load")]
fn load_modules() {
    let Ok(modules) = std::fs::read_dir("/lib/modules") else {
        // No modules folder, don't load any module
        return;
    };

    // Load network modules
    let mut potential_modules: Vec<String> =
        modules
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| entry.path().to_str().map(String::from))
            .collect();

    // Sort by alpahbetical order
    potential_modules.sort();
    potential_modules.iter().for_each(|file| {
        if let Err(errno) = load_module(file.as_str()) {
            println!("[minimal-linux] ...failed with result: {errno}");
        }
    });
}

#[cfg(feature = "modules-load")]
fn load_module(path: &str) -> Result<(), Errno> {
    println!("[minimal-linux] load kernel module: {}", path);

    let path = CString::new(path).unwrap();
    let path = path.as_c_str().as_ptr();

    let empty_string = CString::new("").unwrap();
    let empty_string = empty_string.as_c_str().as_ptr();

    unsafe {
        let fd = syscall!(Sysno::open, path, O_RDONLY)?;
        syscall!(Sysno::finit_module, fd, empty_string, 0)?;
    }

    Ok(())
}

/// Program arguments from the kernel cmdline.
///
/// Always read from `/proc/cmdline`: the argv the kernel hands PID 1 starts
/// with `/init` and silently drops tokens containing `.`.
///
/// Boot parameters (`console=`, `reboot=`, …) are stripped; workload tokens
/// (absolute paths, flags and harness `key=value` args) are kept.
pub fn args() -> Vec<String> {
    let argv: Vec<String> = std::env::args().collect();
    let _ = ensure_procfs();
    let Ok(cmdline) = std::fs::read_to_string("/proc/cmdline") else {
        return argv;
    };
    application_argv_from_cmdline(&cmdline)
}

fn application_argv_from_cmdline(cmdline: &str) -> Vec<String> {
    cmdline
        .split_whitespace()
        .filter(|token| is_application_token(token))
        .map(str::to_string)
        .collect()
}

fn is_application_token(token: &str) -> bool {
    if token == "/init" {
        return false;
    }
    if token.starts_with('/') {
        return true;
    }
    const APP_PREFIXES: &[&str] = &["testname=", "test_argument=", "dest="];
    if APP_PREFIXES.iter().any(|prefix| token.starts_with(prefix)) {
        return true;
    }
    // Kernel/firmware parameters (console=, ARG1=, net.ifnames=0, …).
    !token.contains('=')
}

fn cmdline_value(key_prefix: &str) -> Option<String> {
    if let Some(value) = std::env::args().find_map(|a| a.strip_prefix(key_prefix).map(str::to_string))
    {
        return Some(value);
    }
    ensure_procfs().ok()?;
    let cmdline = std::fs::read_to_string("/proc/cmdline").ok()?;
    cmdline
        .split_whitespace()
        .find_map(|part| part.strip_prefix(key_prefix).map(str::to_string))
}

fn bring_up_network(ip: Ipv4Addr) -> io::Result<()> {
    let sock = ifreq_socket()?;
    let fd = sock.as_raw_fd();
    let iface = wait_for_netdev(fd)?;
    link_set_up(fd, &iface)?;
    addr_add_v4(fd, &iface, ip, PREFIX_LEN)?;
    if let Err(e) = route_default_v4(fd, &iface, GATEWAY) {
        println!(
            "[minimal-linux] default route failed: {e} (on-link /24 may still work)"
        );
    }
    println!("[minimal-linux] network ready on {iface}");
    Ok(())
}

fn ensure_procfs() -> io::Result<()> {
    if PROC_MOUNTED.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(());
    }
    std::fs::create_dir_all("/proc")?;
    let source = CString::new("proc").unwrap();
    let target = CString::new("/proc").unwrap();
    let fstype = CString::new("proc").unwrap();
    let ret = unsafe {
        libc::mount(
            source.as_ptr(),
            target.as_ptr(),
            fstype.as_ptr(),
            0,
            ptr::null(),
        )
    };
    if ret < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EBUSY) {
            eprintln!("[minimal-linux] mount procfs failed: {err}");
            return Err(err);
        }
    }
    PROC_MOUNTED.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

fn ensure_dev_null() -> io::Result<()> {
    std::fs::create_dir_all("/dev")?;
    let path = CString::new("/dev/null").unwrap();
    let ret = unsafe { libc::mknod(path.as_ptr(), libc::S_IFCHR | 0o666, libc::makedev(1, 3)) };
    if ret < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EEXIST) {
            eprintln!("[minimal-linux] mknod /dev/null failed: {err}");
            return Err(err);
        }
    }
    Ok(())
}

/// Route stdout/stderr through printk, which reaches the serial console without UART interrupts.
fn redirect_output_to_kmsg() -> io::Result<()> {
    let path = CString::new("/dev/kmsg").unwrap();
    let ret = unsafe { libc::mknod(path.as_ptr(), libc::S_IFCHR | 0o600, libc::makedev(1, 11)) };
    if ret < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EEXIST) {
            return Err(err);
        }
    }
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let kmsg = unsafe { OwnedFd::from_raw_fd(fd) };
    for target in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        if unsafe { libc::dup2(kmsg.as_raw_fd(), target) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn list_netdevs() -> io::Result<Vec<String>> {
    let dev = std::fs::read_to_string("/proc/net/dev")?;
    Ok(dev
        .lines()
        .skip(2)
        .filter_map(|line| {
            let name = line.split(':').next()?.trim();
            if name.is_empty() || name == "lo" {
                None
            } else {
                Some(name.to_string())
            }
        })
        .collect())
}

fn iface_ioctl_ok(fd: c_int, iface: &str) -> bool {
    let mut ifr: ifreq = unsafe { std::mem::zeroed() };
    if set_if_name(&mut ifr, iface).is_err() {
        return false;
    }
    (unsafe { libc::ioctl(fd, SIOCGIFFLAGS as libc::Ioctl, &mut ifr) }) >= 0
}

fn wait_for_netdev(fd: c_int) -> io::Result<String> {
    const ATTEMPTS: u32 = 250;
    const DELAY: Duration = Duration::from_millis(20);

    for attempt in 0..ATTEMPTS {
        if let Ok(ifaces) = list_netdevs() {
            if !ifaces.is_empty() {
                let pick = if ifaces.iter().any(|n| n == IFACE) {
                    IFACE.to_string()
                } else {
                    println!(
                        "[minimal-linux] {IFACE} missing; using {} (seen {ifaces:?})",
                        ifaces[0]
                    );
                    ifaces[0].clone()
                };
                if iface_ioctl_ok(fd, &pick) {
                    return Ok(pick);
                }
            }
        }
        if attempt == 0 || attempt % 50 == 49 {
            if let Ok(ifaces) = list_netdevs() {
                println!("[minimal-linux] netdevs: {ifaces:?}");
            }
        }
        std::thread::sleep(DELAY);
    }
    let ifaces = list_netdevs().unwrap_or_default();
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("timed out waiting for a network interface; netdevs={ifaces:?}"),
    ))
}

fn ifreq_socket() -> io::Result<OwnedFd> {
    let fd = unsafe { libc::socket(AF_INET, SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn set_if_name(ifr: &mut ifreq, name: &str) -> io::Result<()> {
    let b = name.as_bytes();
    if b.len() >= libc::IFNAMSIZ as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("interface name too long: {name:?}"),
        ));
    }
    ifr.ifr_name.fill(0);
    for (i, &byte) in b.iter().enumerate() {
        ifr.ifr_name[i] = byte as c_char;
    }
    Ok(())
}

fn ipv4_to_in_addr(ip: Ipv4Addr) -> in_addr {
    in_addr {
        s_addr: u32::from(ip).to_be(),
    }
}

fn ipv4_to_sockaddr_in(ip: Ipv4Addr) -> sockaddr_in {
    let mut sa: sockaddr_in = unsafe { std::mem::zeroed() };
    sa.sin_family = AF_INET as _;
    sa.sin_addr = ipv4_to_in_addr(ip);
    sa
}

fn prefix_to_netmask(prefix: u8) -> Ipv4Addr {
    assert!(prefix <= 32);
    let bits = if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    };
    Ipv4Addr::from(bits)
}

fn copy_sockaddr_to_ifr_addr(ifr: &mut ifreq, sa: &sockaddr_in) {
    unsafe {
        ptr::copy_nonoverlapping(
            sa as *const sockaddr_in as *const sockaddr,
            &mut ifr.ifr_ifru.ifru_addr as *mut sockaddr,
            1,
        );
    }
}

fn copy_sockaddr_to_ifr_netmask(ifr: &mut ifreq, sa: &sockaddr_in) {
    unsafe {
        ptr::copy_nonoverlapping(
            sa as *const sockaddr_in as *const sockaddr,
            &mut ifr.ifr_ifru.ifru_netmask as *mut sockaddr,
            1,
        );
    }
}

fn link_set_up(fd: c_int, iface: &str) -> io::Result<()> {
    let mut ifr: ifreq = unsafe { std::mem::zeroed() };
    set_if_name(&mut ifr, iface)?;

    if unsafe { libc::ioctl(fd, SIOCGIFFLAGS as libc::Ioctl, &mut ifr) } < 0 {
        return Err(io::Error::last_os_error());
    }

    let flags = unsafe { ifr.ifr_ifru.ifru_flags as c_int };
    ifr.ifr_ifru.ifru_flags = (flags | IFF_UP) as _;

    if unsafe { libc::ioctl(fd, SIOCSIFFLAGS as libc::Ioctl, &ifr) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn addr_add_v4(fd: c_int, iface: &str, ip: Ipv4Addr, prefix: u8) -> io::Result<()> {
    let mut ifr: ifreq = unsafe { std::mem::zeroed() };
    set_if_name(&mut ifr, iface)?;

    let sa = ipv4_to_sockaddr_in(ip);
    copy_sockaddr_to_ifr_addr(&mut ifr, &sa);
    if unsafe { libc::ioctl(fd, SIOCSIFADDR as libc::Ioctl, &ifr) } < 0 {
        return Err(io::Error::last_os_error());
    }

    let mask = prefix_to_netmask(prefix);
    let sa = ipv4_to_sockaddr_in(mask);
    copy_sockaddr_to_ifr_netmask(&mut ifr, &sa);
    if unsafe { libc::ioctl(fd, SIOCSIFNETMASK as libc::Ioctl, &ifr) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn route_default_v4(fd: c_int, iface: &str, gw: Ipv4Addr) -> io::Result<()> {
    let mut rt: libc::rtentry = unsafe { std::mem::zeroed() };

    let dst = ipv4_to_sockaddr_in(Ipv4Addr::UNSPECIFIED);
    unsafe {
        ptr::copy_nonoverlapping(
            &dst as *const sockaddr_in as *const sockaddr,
            &mut rt.rt_dst as *mut sockaddr,
            1,
        );
    }

    let gateway = ipv4_to_sockaddr_in(gw);
    unsafe {
        ptr::copy_nonoverlapping(
            &gateway as *const sockaddr_in as *const sockaddr,
            &mut rt.rt_gateway as *mut sockaddr,
            1,
        );
    }

    rt.rt_flags = (RTF_UP | RTF_GATEWAY) as c_ushort;

    let dev = CString::new(iface).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    rt.rt_dev = dev.as_ptr() as *mut c_char;

    if unsafe { libc::ioctl(fd, SIOCADDRT as libc::Ioctl, &rt) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

//! Linux guest shutdown helpers for minimal-initrd benchmarks.
//!
//! Enable exactly one of `cloud-hypervisor`, `firecracker`, or `qemu-microvm` per build.

use std::io::Write;

fn flush_serial() {
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
}

fn halt_forever() -> ! {
    println!("Warning! halt_forever");
    loop {
        unsafe { libc::pause() };
    }
}

/// Firecracker and QEMU microvm have no ACPI S5; use `reboot=k` on the kernel cmdline and restart here.
pub fn power_off() -> ! {
    flush_serial();
    unsafe {
        libc::sync();
        #[cfg(any(feature = "firecracker", feature = "qemu-microvm"))]
        let _ = libc::reboot(libc::RB_AUTOBOOT);
        #[cfg(feature = "cloud-hypervisor")]
        let _ = libc::reboot(libc::RB_POWER_OFF);
    }
    halt_forever()
}

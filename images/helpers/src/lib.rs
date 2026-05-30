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

/// Cloud Hypervisor ACPI PM1a at port `0x600`.
#[cfg(feature = "cloud-hypervisor")]
pub fn power_off() -> ! {
    flush_serial();
    unsafe {
        libc::sync();
        libc::iopl(3);
        use x86_64::instructions::port::Port;
        let mut port = Port::<u16>::new(0x600);
        let bits: u16 = (1 << 2) | (1 << 4) | (1 << 5);
        port.write(bits);
    }
    halt_forever()
}

/// Firecracker has no ACPI S5; use `reboot=k` on the kernel cmdline and restart here.
#[cfg(feature = "firecracker")]
pub fn power_off() -> ! {
    flush_serial();
    unsafe {
        libc::sync();
        let _ = libc::reboot(libc::RB_AUTOBOOT);
    }
    halt_forever()
}

/// QEMU microvm `isa-debug-exit` device.
#[cfg(feature = "qemu-microvm")]
pub fn power_off() -> ! {
    flush_serial();
    unsafe {
        libc::sync();
        std::arch::asm!("out dx, al", in("dx") 0xf4u16, in("al") 0u8);
    }
    halt_forever()
}

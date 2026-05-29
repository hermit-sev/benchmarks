#[cfg(target_os = "hermit")]
use hermit as _;

use std::time::Duration;
use std::{fs, thread};

#[cfg(all(feature = "cloud-hypervisor", target_arch = "x86_64"))]
use x86_64::instructions::port::Port;

#[cfg(feature = "snapshot")]
unsafe extern "C" {
    fn sys_snapshot(resume_params: *mut u8, len: u64) -> u64;
}

#[cfg(feature = "libc-debug-exit-shutdown")]
fn power_off() -> ! {
    // Exit the VM from userspace. We assume PID 1 runs as root.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    unsafe {
        libc::iopl(3);

        #[cfg(feature = "cloud-hypervisor")]
        {
            let mut acpi_port: Port<u16> = Port::new(0x600);
            let bits: u16 = (1 << 2) | (1 << 4) | (1 << 5);
            acpi_port.write(bits);
        }

        // Fallback for QEMU microvm.
        std::arch::asm!("out dx, al", in("dx") 0xf4u16, in("al") 0u8);
    }
    std::process::abort();
}

fn main() {
    #[cfg(feature = "snapshot")]
    unsafe {
        sys_snapshot(core::ptr::null_mut(), 0);
    }

    println!("Hello world!");
    thread::sleep(Duration::new(10,0));

    #[cfg(feature = "libc-debug-exit-shutdown")]
    power_off();
}

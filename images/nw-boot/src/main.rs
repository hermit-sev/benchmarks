use std::io::Write;
use std::net::TcpStream;

#[cfg(target_os = "hermit")]
use hermit as _;

#[cfg(all(feature = "cloud-hypervisor", target_arch = "x86_64"))]
use x86_64::instructions::port::Port;

#[cfg(feature = "snapshot")]
unsafe extern "C" {
    fn sys_snapshot(resume_params: *mut u8, len: u64) -> u64;
}

const DEFAULT_DEST: &str = "10.0.5.2:9976";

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

fn send_once(dest: &str) {
    println!("Sending one byte to {dest}");
    let mut stream = TcpStream::connect(dest).expect("connect to host");
    stream.write_all(b"x").expect("send one byte");
    println!("Sent one byte to {dest}");
}

fn main() {
    #[cfg(feature = "minimal_linux")]
    minimal_linux_setup::prepare().expect("minimal linux setup failed");

    let dest = {
        #[cfg(feature = "snapshot")]
        {
            let mut args_buf = [0u8; 128];
            let args_len =
                unsafe { sys_snapshot(args_buf.as_mut_ptr(), args_buf.len() as u64) } as usize;
            let s = core::str::from_utf8(&args_buf[..args_len]).unwrap();
            s.split_whitespace()
                .find_map(|a| a.strip_prefix("dest="))
                .map(str::to_string)
                .unwrap()
        }
        #[cfg(not(feature = "snapshot"))]
        {
            #[cfg(feature = "minimal_linux")]
            let args: Vec<String> =  minimal_linux_setup::args() ;
            #[cfg(not(feature = "minimal_linux"))]
            let args: Vec<String> =  std::env::args().skip(1).collect() ;
            args.iter()
                .find_map(|a| a.strip_prefix("dest="))
                .map(str::to_string)
                .unwrap_or_else(|| DEFAULT_DEST.to_string())
        }
    };

    send_once(&dest);

    #[cfg(feature = "libc-debug-exit-shutdown")]
    power_off();
}

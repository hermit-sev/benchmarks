#![allow(dead_code)]
#![allow(unused_imports)]

use std::{
    env,
    fs::File,
    io::{Error, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener, TcpStream},
    time::Instant,
};

#[cfg(target_os = "hermit")]
use hermit as _;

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

fn send_bench(host_ip_send_cnt: &str) -> Result<(), Error> {
    let v = host_ip_send_cnt.split("/").collect::<Vec<_>>();

    let total_bytes: u64 = v[1].parse().unwrap();

    let mut stream = TcpStream::connect(v[0]).expect("Can't connect to host");

    let buf = vec![123u8; 64 * 1024]; // Bytes without meaning
    let mut sent: u64 = 0;

    let start = Instant::now();

    while sent < total_bytes {
        let remaining = (total_bytes - sent) as usize;
        let to_send = remaining.min(buf.len());
        stream.write_all(&buf[..to_send]).unwrap();
        sent += to_send as u64;
    }

    stream.shutdown(Shutdown::Write).unwrap();
    let elapsed = start.elapsed();
    let secs = elapsed.as_secs_f64();

    println!("Sent {sent} bytes in {secs:.3} s");
    let mbit = (sent as f64 * 8.0) / (secs * 1_000_000.0);
    println!("Throughput (sending): {mbit:.2} Mbit/s");

    Ok(())
}

fn receive_bench() -> Result<(), Error> {
    let listener = TcpListener::bind("0.0.0.0:9975").unwrap();
    println!("Waiting for connection...");

    let (mut stream, peer) = listener.accept()?;
    println!("Got connection from {peer}");

    stream.set_nodelay(true)?;

    let mut buf = vec![0u8; 8192];
    let mut received: u64 = 0;

    let start = Instant::now();

    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            // connection terminated
            break;
        }
        received += n as u64;
    }

    let elapsed = start.elapsed();
    let secs = elapsed.as_secs_f64();

    println!("Received {received} Bytes in {secs:.3} s");
    let mbit = (received as f64 * 8.0) / (secs * 1_000_000.0);
    println!("Throughput (receiving): {mbit:.2} Mbit/s");

    Ok(())
}

fn main() {
    #[cfg(feature = "minimal_linux")]
    minimal_linux_setup::prepare().expect("minimal linux setup failed");

    #[cfg(feature = "snapshot")]
    unsafe {
        sys_snapshot(std::ptr::null_mut(), 0);
    }

    let args: Vec<String> = {
        #[cfg(feature = "minimal_linux")]
        {
            minimal_linux_setup::args()
        }
        #[cfg(not(feature = "minimal_linux"))]
        {
            env::args().collect()
        }
    };
    println!("args: {args:?}");
    let testname = args
        .iter()
        .find_map(|a| a.strip_prefix("testname="))
        .expect("testname= missing")
        .to_string();
    let test_argument = args
        .iter()
        .find_map(|a| a.strip_prefix("test_argument="))
        .expect("test_argument= missing")
        .to_string();

    println!("Network Test - {testname}");

    match testname.as_str() {
        "receive_bench" => receive_bench(),
        "send_bench" => send_bench(&test_argument),
        _ => panic!("test {testname} not found"),
    }
    .unwrap();

    #[cfg(feature = "libc-debug-exit-shutdown")]
    power_off();
}

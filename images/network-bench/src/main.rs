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
	let listener = TcpListener::bind("127.0.0.1:9975").unwrap();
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

#[cfg(feature = "snapshot")]
unsafe extern "C" {
	fn sys_snapshot(resume_params: *mut u8, len: u64) -> u64 ;
}

fn main() {
	#[cfg(feature = "snapshot")]
	unsafe {
		sys_snapshot(std::ptr::null_mut(), 0);
	}
	let args: Vec<String> = env::args().collect();
	println!("args: {args:?}");
	let testname = &args[1].split('=').collect::<Vec<_>>()[1];
	let test_argument = &args[2].split('=').collect::<Vec<_>>()[1];

	println!("Network Test - {testname}");

	match *testname {
		"receive_bench" => receive_bench(),
		"send_bench" => send_bench(test_argument),
		_ => panic!("test {testname} not found"),
	}.unwrap();

	#[cfg(feature = "cloud-hypervisor")]
	shutdown_via_acpi();
}

#[cfg(feature = "cloud-hypervisor")]
fn shutdown_via_acpi() {
	use x86_64::instructions::port::Port;

	let mut acpi_port = Port::new(0x600);
	unsafe {
		let bits: u16 = 1 << 2 | 1 << 4 | 1 << 5;
		acpi_port.write(bits);
	}}

#[cfg(target_os = "hermit")]
use hermit as _;

fn main() {
	println!("Hello world!");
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
	}
}

#[cfg(target_os = "hermit")]
use hermit as _;

#[cfg(feature = "snapshot")]
unsafe extern "C" {
	fn sys_snapshot() -> u32;
}

#[cfg(feature = "libc-debug-exit-shutdown")]
fn power_off() -> ! {
	// Exit via QEMU's `isa-debug-exit` device on port 0x0f4. Requires the I/O
	// privilege level to be raised so userspace can execute `out`.
	#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
	unsafe {
		libc::iopl(3);
		std::arch::asm!("out dx, al", in("dx") 0xf4u16, in("al") 0u8);
	}
	std::process::abort();
}

fn main() {
	#[cfg(feature = "snapshot")]
	unsafe {
		sys_snapshot();
	}

	println!("Hello world!");

	#[cfg(feature = "libc-debug-exit-shutdown")]
	power_off();
}
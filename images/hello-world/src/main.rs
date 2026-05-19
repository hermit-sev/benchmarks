#[cfg(target_os = "hermit")]
use hermit as _;

#[cfg(feature = "snapshot")]
unsafe extern "C" {
	fn sys_snapshot() -> u32;
}

fn main() {
	#[cfg(feature = "snapshot")]
	unsafe {
		sys_snapshot();
	}

	println!("Hello world!");
}
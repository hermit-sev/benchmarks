#[cfg(target_os = "hermit")]
use hermit as _;

use std::thread;
use std::time::Duration;

#[cfg(feature = "snapshot")]
unsafe extern "C" {
    fn sys_snapshot(resume_params: *mut u8, len: u64) -> u64;
}

fn main() {
    #[cfg(feature = "snapshot")]
    unsafe {
        sys_snapshot(core::ptr::null_mut(), 0);
    }

    println!("Hello world!");
    thread::sleep(Duration::from_secs(10));

    #[cfg(feature = "application-shutdown")]
    helpers::power_off();
}

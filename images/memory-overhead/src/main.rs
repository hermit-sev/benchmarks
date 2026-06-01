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

    #[cfg(all(target_os = "linux", not(target_env = "musl")))]
    const SLEEP_SECS: u64 = 25;
    #[cfg(any(target_os = "hermit", target_env = "musl"))]
    const SLEEP_SECS: u64 = 10;
    thread::sleep(Duration::from_secs(SLEEP_SECS));

    #[cfg(feature = "application-shutdown")]
    helpers::power_off();
}

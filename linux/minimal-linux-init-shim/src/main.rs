use std::process::{Command, Stdio};

fn main() {
    #[cfg(feature = "minimal_linux")]
    if let Err(e) = minimal_linux_setup::prepare() {
        eprintln!("[minimal-linux-init-shim] minimal linux setup failed: {e}");
    }

    let args = workload_argv();
    if args.is_empty() {
        eprintln!("[minimal-linux-init-shim] no workload argv on kernel cmdline");
        std::process::exit(1);
    }
    let program = &args[0];
    let argv_tail = &args[1..];

    let mut cmd = Command::new(program);
    cmd.args(argv_tail)
        .env("PYTHONHOME", "/python-root")
        .env(
            "PYTHONPATH",
            "/python-root/lib/python3.11/site-packages",
        )
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    match cmd.status() {
        Ok(status) => {
            if !status.success() {
                eprintln!("[minimal-linux-init-shim] {program} exited with {status}");
            }
        }
        Err(e) => {
            eprintln!("[minimal-linux-init-shim] failed to execute {program}: {e}");
        }
    }

    #[cfg(feature = "application-shutdown")]
    helpers::power_off();

    #[cfg(not(feature = "application-shutdown"))]
    std::process::exit(1);
}

fn workload_argv() -> Vec<String> {
    #[cfg(feature = "minimal_linux")]
    {
        return minimal_linux_setup::args();
    }
    #[cfg(not(feature = "minimal_linux"))]
    {
        std::env::args().collect()
    }
}

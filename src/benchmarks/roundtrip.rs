use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::cli::RunArgs;
use crate::hypervisor::{HypervisorBackend, SpawnOpts};

use super::spawn_guest;

const LISTEN_PORT: u16 = 8008;

pub fn tcp_roundtrip_iteration(
    backend: &dyn HypervisorBackend,
    args: &RunArgs,
    opts: &SpawnOpts,
) -> Result<Duration> {
    let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], LISTEN_PORT)))
        .context("bind TCP listener")?;

    let start = Instant::now();
    let _vm = spawn_guest(backend, args, opts)?;

    let (stream, _) = listener.accept().context("wait for guest TCP connection")?;
    let elapsed = start.elapsed();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let _ = reader.read_line(&mut line);

    Ok(elapsed)
}

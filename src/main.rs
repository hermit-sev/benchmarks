use std::net::TcpListener;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind("0.0.0.0:8008").unwrap();

    let boot_start = Instant::now();

    let mut child = Command::new("qemu-system-x86_64")
    .args([
        "-enable-kvm",
        "-cpu", "host",
        "-machine", "type=q35",
        "-m", "2G",
        "-netdev", "id=net00,type=user",
        "-device", "virtio-net-pci,netdev=net00",
        "-drive", "if=virtio,format=qcow2,file=./alma-test.qcow2",
    ]).spawn()?;

    let (stream, _addr) = listener.accept().unwrap();
    let elapsed = boot_start.elapsed();

    let reader = BufReader::new(&stream);
    for line in reader.lines() {
        println!("Message received: {:?}, the boot took {elapsed:?}", line.unwrap());
    }

    child.kill().unwrap();

    Ok(())
}
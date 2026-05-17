This is a small script that starts an Alma Linux VM which has a systemd service sending 1 TCP packet after boot and immediately after kills the VM.

The credentials for the VM (in case the script needs to be adapted) are (very secure, I know):
user: root
pw: 1234

The source code for the executable is in `./sender/src/main.rs`, the service is located in `/etc/systemd/system/sender.service`.
When the source code of the executable is edited, make sure to recompile it (`cargo build --release`) and copy the executable to `/usr/local/bin/sender`.
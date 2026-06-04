#!/bin/bash
set -e

/usr/libexec/virtiofsd \
    --socket-path=/tmp/vhostqemu \
    --shared-dir ./python-root \
    --announce-submounts \
    --sandbox none \
    --seccomp none \
    --inode-file-handles=never &

QEMU_FLAGS=(
    "-smp" "1"
    "-m" "1G"
    "-device" "isa-debug-exit,iobase=0xf4,iosize=0x04"
    "-display" "none"
    "-serial" "stdio"
    "-chardev" "socket,id=char0,path=/tmp/vhostqemu"
    "-device" "vhost-user-fs-pci,queue-size=1024,packed=on,chardev=char0,tag=python-root"
    "-object" "memory-backend-file,id=mem,size=1G,mem-path=/dev/shm,share=on"
    "-numa" "node,memdev=mem"
    "-kernel" "hermit-loader-x86_64"
    "-initrd" "python-root/bin/python3.11"
    "-append" "-- /python-root/bench.py"
    #"-append" "-- /opt/hello.py"
)

if [[ "$1" == "--debug" ]]; then
    QEMU_FLAGS+=("-s" "-S")
else
    QEMU_FLAGS+=("-cpu" "host" "-enable-kvm")
fi

qemu-system-x86_64 "${QEMU_FLAGS[@]}"

echo "waiting for virtiofsd to end"

wait

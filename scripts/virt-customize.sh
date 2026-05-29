#!/bin/bash

# $1: image file
# $2: benchmark binary
# $3: benchmark service file

set -e

sudo virt-customize -a $1 \
    --upload $2:/usr/local/bin/benchmark \
    --upload $3:/etc/systemd/system/benchmark.service \
    --run-command 'systemctl enable benchmark.service' \
    --run-command 'systemctl disable firewalld.service 2>/dev/null || true'

# cloud-localds my-seed.img user-data.yaml

# If you're on OpenSUSE, the above will not work, the following command works identical
# mkisofs -output my-seed.img -volid cidata -joliet -rock user-data.yaml


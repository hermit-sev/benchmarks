#!/bin/bash

# Creates or deletes tap devices 10 to 21 and a bridge0 interface, which connects these.
# Requires root privileges.

set -e

RANGE_START=10
RANGE_END=21
BRIDGE_IP=10.0.5.2
MTU=${MTU:-65521}

if [ "$1" = "--delete" ]; then
    echo "Deleting tap devices tap10 to tap21 and bridge0 interface"
    for i in $(seq $RANGE_START $RANGE_END); do
        # ip link set dev tap${i} down
        ip link delete tap${i} || true
    done
    ip link set bridge0 down
    ip link delete bridge0 type bridge
else
    echo "Creating tap devices tap10 to tap21 and bridge0 interface"
    ip link add bridge0 type bridge
    ip link set bridge0 up
    ip addr add ${BRIDGE_IP}/24 brd + dev bridge0
    # ip tuntap add dev tap10 mode tap one_queue
    for i in $(seq $RANGE_START $RANGE_END); do
        ip tuntap add dev tap${i} mode tap one_queue
        ip link set dev tap${i} mtu ${MTU}
        ip link set dev tap${i} up
        ip link set tap${i} master bridge0
    done
    ip link set dev bridge0 mtu ${MTU}
fi
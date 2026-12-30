#!/bin/bash

check() { return 0; }
depends() { echo base; }

installkernel() {
    hostonly="" instmods ntfs3 loop ext4 btrfs
}

install() {
    inst_multiple blkid losetup mount mkdir sleep ln
    inst_hook pre-mount 95 "$moddir/winlux-loop-mount.sh"
}

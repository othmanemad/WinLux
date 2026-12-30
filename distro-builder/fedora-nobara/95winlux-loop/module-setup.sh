#!/bin/bash

check() { return 0; }
depends() { echo base; }

installkernel() {
    hostonly="" instmods ntfs3 exfat vfat loop ext4 btrfs nvme ahci vmd usb_storage uas sdhci_pci mmc_block
}

install() {
    inst_multiple udevadm blkid losetup mount umount mkdir sleep ln sed tr grep
    inst_hook initqueue/settled 95 "$moddir/winlux-loop-mount.sh"
    inst_hook pre-pivot 95 "$moddir/winlux-host-move.sh"
}

#!/bin/bash

check() { return 0; }
depends() { echo base; }

installkernel() {
    hostonly="" instmods ntfs3 exfat vfat nls_utf8 loop ext4 btrfs nvme ahci vmd usb_storage uas sdhci_pci mmc_block virtio_blk virtio_pci virtio_scsi
}

install() {
    inst_multiple udevadm blkid losetup mount umount mkdir sleep ln sed tr grep
    inst_hook initqueue/settled 95 "$moddir/winlux-loop-mount.sh"
    inst_hook pre-pivot 95 "$moddir/winlux-host-move.sh"
}

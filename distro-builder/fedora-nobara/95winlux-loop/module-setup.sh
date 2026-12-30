#!/bin/bash

check() { return 0; }
depends() { echo base; }

installkernel() {
    hostonly="" instmods ntfs3 fuse exfat vfat nls_utf8 nls_cp437 nls_iso8859_1 loop ext4 btrfs nvme ahci vmd xhci_pci ehci_pci usb_storage uas sdhci_pci mmc_block virtio_blk virtio_pci virtio_scsi vmw_pvscsi hv_storvsc
}

install() {
    inst_multiple udevadm blkid losetup mount umount mkdir sleep ln sed tr grep
    inst_multiple -o ntfs-3g mount.ntfs-3g
    inst_hook initqueue/settled 95 "$moddir/winlux-loop-mount.sh"
    inst_hook pre-pivot 95 "$moddir/winlux-host-move.sh"
}

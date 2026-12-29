# WinLux Distro Builder

Build reproducible, loop-bootable `.img.zst` bundles for **WinLux** using open-source templates.

## Universal Bundle Format

A WinLux-compatible bundle directory contains:

| File | Required | Description |
| :--- | :---: | :--- |
| `rootfs.img.zst` | Yes | Zstd-compressed `ext4` or `btrfs` root filesystem image with the `winlux-loop` hook |
| `winlux-manifest.json` | Yes | Distro ID, name, root FS type, UUID, uncompressed size, kernel/initramfs paths |
| `winlux-grubx64.efi` | Yes | Standalone GRUB UEFI loader (`ntfs`, `loopback`, `ext2`, `btrfs`, `search_fs_uuid`) |
| `<distro-id>.ico` | Optional | Multi-size Windows icon copied to `C:\WinLux\<id>\` for the Desktop shortcut |
| `shimx64.efi`, `mmx64.efi`, `winlux-mok.cer`, `vmlinuz`, `initramfs.img` | Optional | Secure Boot payload (when `secure_boot: true` in manifest) |

## Example: `winlux-manifest.json`

```json
{
  "version": 1,
  "distro_id": "cachyos",
  "distro_name": "CachyOS",
  "root_fs": "ext4",
  "root_uuid": "00000000-0000-0000-0000-000000000000",
  "uncompressed_bytes": 4294967296,
  "secure_boot": false,
  "kernel": "/boot/vmlinuz-linux-cachyos",
  "initramfs": "/boot/initramfs-linux-cachyos.img"
}
```

## Building an Arch or CachyOS Bundle

```bash
cd arch-cachyos
./build-distro.sh --distro cachyos --desktop kde --size-gib 14 --dry-run
sudo ./build-distro.sh --distro cachyos --desktop kde --size-gib 14 --out ../../out/cachyos
```

# WinLux Distro Builder

Build reproducible, loop-bootable `.img.zst` **persistent bundles** for **WinLux** using open-source templates.

A **Persistent Bundle (`.img.zst`)** saves all of your files, folders, apps, drivers, and settings permanently across reboots — unlike a standard `.iso` file, which boots a temporary live session.

## Already Prebuilt Inside WinLux

WinLux already provides one-click, SHA-256-verified unofficial community-built persistent bundles for:

- **CachyOS** (`bundle-cachyos`)
- **Ubuntu 24.04 LTS** (`bundle-ubuntu`)
- **Fedora 41** (`bundle-fedora`)
- **Nobara 41** (`bundle-nobara`)
- **Bazzite** (`bundle-bazzite`)

If you want a distro or desktop flavor that is not prebuilt yet, follow Option A or Option B below.

---

## Option A — Build on a Linux PC or WSL2 (Ubuntu)

### Prerequisites

- 64-bit Linux host (or WSL2 Ubuntu with loop-device support)
- `sudo` privileges
- At least 25–35 GiB of free disk space
- Tools required by the target builder (each script checks and reports missing packages):
  - **Arch / CachyOS:** `arch-install-scripts` (`pacstrap`), `e2fsprogs`, `zstd`, `grub`, `dosfstools`, `squashfs-tools`
  - **Ubuntu / Debian:** `debootstrap`, `e2fsprogs`, `zstd`, `grub-efi-amd64-bin`, `grub-common`, `dosfstools`
  - **Fedora / Nobara:** `dnf` (or `dnf5`), `e2fsprogs`, `zstd`, `grub2-efi-x64-modules`, `grub2-tools-extra`, `dosfstools`
  - **Bazzite / Universal Blue OCI:** `podman` or `skopeo` / `umoci`, `e2fsprogs`, `zstd`, `grub-efi-amd64-bin`, `grub-common`, `dosfstools`

Clone the repository first:

```bash
git clone https://github.com/pittyright-sudo/WinLux.git
cd WinLux/distro-builder
```

### 1. Arch Linux / CachyOS

```bash
# Arch Linux (dry run first to preview settings)
./arch-cachyos/build-distro.sh --distro arch --desktop kde --size-gib 14 --dry-run
sudo ./arch-cachyos/build-distro.sh --distro arch --desktop kde --size-gib 14 --out ./out/arch

# CachyOS
sudo ./arch-cachyos/build-distro.sh --distro cachyos --desktop kde --size-gib 14 --out ./out/cachyos
```

### 2. Ubuntu / Debian

```bash
# Ubuntu 24.04 LTS (noble)
sudo ./debian-ubuntu/build-distro.sh --distro ubuntu --suite noble --desktop gnome --size-gib 14 --out ./out/ubuntu

# Debian (bookworm / trixie)
sudo ./debian-ubuntu/build-distro.sh --distro debian --suite bookworm --desktop kde --size-gib 14 --out ./out/debian
```

### 3. Fedora / Nobara

```bash
# Fedora 41
sudo ./fedora-nobara/build-distro.sh --distro fedora --release 41 --size-gib 14 --out ./out/fedora

# Nobara 41
sudo ./fedora-nobara/build-distro.sh --distro nobara --release 41 --size-gib 14 --out ./out/nobara
```

### 4. Bazzite / Universal Blue OCI

```bash
sudo ./bazzite/build-distro.sh --image ghcr.io/ublue-os/bazzite:stable --size-gib 18 --out ./out/bazzite
```

---

## Option B — Build in GitHub Actions (No Linux PC Required)

1. Fork [pittyright-sudo/WinLux](https://github.com/pittyright-sudo/WinLux) on GitHub.
2. Open the **Actions** tab in your fork and select the **Build Persistent Bundles** workflow (`.github/workflows/build-bundles.yml`).
3. Click **Run workflow** to build on GitHub-hosted Linux runners (large images are automatically split into `rootfs.img.zst.part00`, `part01`, ... under 1.8 GiB).
4. Download the generated release assets (or keep them in a single folder after reassembling any split parts).

---

## How to Load Your Custom Bundle in WinLux

1. Copy the output folder containing `rootfs.img.zst`, `winlux-manifest.json`, and `winlux-grubx64.efi` to your Windows PC (for example, `D:\Bundles\my-distro`).
   - *If your image was split into parts (`part00`, `part01`, ...), concatenate them into a single `rootfs.img.zst` before importing.*
2. Open **WinLux** and go to **Install Distro**.
3. Under **Installation Source**, select **WinLux Bundle (`.img.zst`)** -> **Local Bundle Folder**.
4. Click **Browse Folder...** and pick your folder. Wait for the badges to show **Source ready to configure**.
5. Continue through **Step 2 (Storage & Options)** and **Step 3 (Review & Install)**.

---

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

## Legal, Upstream Sources & Trademarks

- All bundles produced by these scripts are **unofficial, reproducible builds** assembled directly from upstream open-source repositories — not affiliated with, sponsored by, or endorsed by any distribution or trademark holder.
- All product names, trademarks, and logos (Arch Linux, CachyOS, Ubuntu, Debian, Fedora, Nobara, Bazzite, Universal Blue, Windows, etc.) belong to their respective owners and are used for identification only.
- Packages inside generated images remain subject to their respective upstream open-source licenses (GPLv2/v3, LGPL, MIT, Apache-2.0, BSD, etc.), with corresponding source available from each distribution's official upstream repositories.
- If you redistribute modified images publicly, review each distribution's trademark policy (for example, removing official distribution branding where required).

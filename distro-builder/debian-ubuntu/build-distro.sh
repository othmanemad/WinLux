#!/usr/bin/env bash
set -euo pipefail
# Reproducible WinLux Persistent Bundle Builder for Ubuntu 24.04 LTS (noble).
# Produces: rootfs.img.zst, winlux-manifest.json, winlux-grubx64.efi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="$(cd "$SCRIPT_DIR/../common" && pwd)"

SUITE="noble"
DISTRO_ID="ubuntu"
DISTRO_NAME="Ubuntu 24.04 LTS"
SIZE_GIB="22"
ZSTD_LEVEL="15"
OUT_DIR="$PWD/out-$DISTRO_ID"
DESKTOP="desktop"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --suite)      SUITE="$2"; shift 2 ;;
    --desktop)    DESKTOP="$2"; shift 2 ;;
    --size-gib)   SIZE_GIB="$2"; shift 2 ;;
    --zstd-level) ZSTD_LEVEL="$2"; shift 2 ;;
    --out)        OUT_DIR="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--suite noble] [--desktop desktop|minimal] [--size-gib 22] [--out DIR]"
      exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

if [[ "$EUID" -ne 0 ]]; then
  echo "ERROR: Run as root (sudo)." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
RAW_IMG="$OUT_DIR/rootfs.img"
WORK_MNT="$(mktemp -d /tmp/winlux-ubuntu.XXXXXX)"
LOOP_DEV=""
cleanup() {
  set +e
  if mountpoint -q "$WORK_MNT/proc"; then umount -l "$WORK_MNT/proc"; fi
  if mountpoint -q "$WORK_MNT/sys";  then umount -l "$WORK_MNT/sys"; fi
  if mountpoint -q "$WORK_MNT/dev";  then umount -l "$WORK_MNT/dev"; fi
  if mountpoint -q "$WORK_MNT";      then sync; umount -R "$WORK_MNT"; fi
  [[ -n "$LOOP_DEV" ]] && losetup -d "$LOOP_DEV" >/dev/null 2>&1 || true
  rmdir "$WORK_MNT" >/dev/null 2>&1 || true
}
trap cleanup EXIT

truncate -s "${SIZE_GIB}G" "$RAW_IMG"
LOOP_DEV="$(losetup -f --show "$RAW_IMG")"
mkfs.ext4 -F -O ^orphan_file -L "WINLUX_UBUNTU" "$LOOP_DEV"
mount -o noatime "$LOOP_DEV" "$WORK_MNT"

debootstrap --arch=amd64 "$SUITE" "$WORK_MNT" http://archive.ubuntu.com/ubuntu/

cat > "$WORK_MNT/etc/apt/sources.list" <<EOF
deb http://archive.ubuntu.com/ubuntu/ ${SUITE} main restricted universe multiverse
deb http://archive.ubuntu.com/ubuntu/ ${SUITE}-updates main restricted universe multiverse
deb http://security.ubuntu.com/ubuntu/ ${SUITE}-security main restricted universe multiverse
EOF

mount --bind /dev "$WORK_MNT/dev"
mount --bind /proc "$WORK_MNT/proc"
mount --bind /sys "$WORK_MNT/sys"

install -Dm755 "$SCRIPT_DIR/winlux-loop-initramfs.hook" "$WORK_MNT/etc/initramfs-tools/hooks/winlux-loop"
install -Dm755 "$SCRIPT_DIR/winlux-loop-localtop.sh"    "$WORK_MNT/etc/initramfs-tools/scripts/local-top/winlux-loop"
install -Dm755 "$SCRIPT_DIR/winlux-host-move.sh"       "$WORK_MNT/etc/initramfs-tools/scripts/local-bottom/winlux-host-move"
install -Dm755 "$COMMON_DIR/winlux-firstboot.py"        "$WORK_MNT/usr/local/bin/winlux-firstboot"
install -Dm644 "$COMMON_DIR/winlux-firstboot.service"   "$WORK_MNT/etc/systemd/system/winlux-firstboot.service"

PKGS="linux-generic linux-firmware initramfs-tools systemd-sysv network-manager wpasupplicant bluez pipewire-pulse wireplumber sudo python3 curl mesa-vulkan-drivers vulkan-tools"
if [[ "$DESKTOP" == "desktop" ]]; then
  PKGS="$PKGS ubuntu-desktop-minimal gdm3 gnome-terminal gnome-text-editor network-manager-gnome file-roller eog"
fi

chroot "$WORK_MNT" env DEBIAN_FRONTEND=noninteractive bash -euo pipefail -c "
  apt-get update
  apt-get install -y --no-install-recommends $PKGS
  systemctl enable NetworkManager.service winlux-firstboot.service
  systemctl enable bluetooth.service || true
  if systemctl list-unit-files gdm3.service >/dev/null 2>&1; then
    systemctl enable gdm3.service
  fi
  update-initramfs -c -k all || update-initramfs -u -k all
  apt-get clean
  rm -rf /var/lib/apt/lists/*
"

KERNEL_FILE="$(ls "$WORK_MNT"/boot/vmlinuz-* | sort -V | tail -n1)"
INITRD_FILE="$(ls "$WORK_MNT"/boot/initrd.img-* | sort -V | tail -n1)"
KERNEL="/boot/$(basename "$KERNEL_FILE")"
INITRD="/boot/$(basename "$INITRD_FILE")"

umount -l "$WORK_MNT/sys" "$WORK_MNT/proc" "$WORK_MNT/dev" || true
sync
umount -R "$WORK_MNT"
losetup -d "$LOOP_DEV"
LOOP_DEV=""

e2fsck -fy "$RAW_IMG" || true
resize2fs -M "$RAW_IMG"

ROOT_UUID="$(blkid -s UUID -o value "$RAW_IMG")"
RAW_BYTES="$(stat -c %s "$RAW_IMG")"
cat > "$OUT_DIR/winlux-manifest.json" <<EOF
{
  "version": 1,
  "distro_id": "$DISTRO_ID",
  "distro_name": "$DISTRO_NAME",
  "root_fs": "ext4",
  "root_uuid": "$ROOT_UUID",
  "uncompressed_bytes": $RAW_BYTES,
  "secure_boot": false,
  "kernel": "$KERNEL",
  "initramfs": "$INITRD"
}
EOF

zstd -T0 "-${ZSTD_LEVEL}" --rm -f "$RAW_IMG" -o "$OUT_DIR/rootfs.img.zst"
"$COMMON_DIR/build-efi.sh" "$OUT_DIR"
echo "WinLux Ubuntu bundle built in $OUT_DIR"

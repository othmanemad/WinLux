#!/usr/bin/env bash
set -euo pipefail
# Reproducible WinLux Bundle Builder for Arch Linux & CachyOS.
# Produces: rootfs.img.zst, winlux-manifest.json, winlux-grubx64.efi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="$(cd "$SCRIPT_DIR/../common" && pwd)"

DISTRO="arch"
DESKTOP="minimal"
FS_TYPE="ext4"
SIZE_GIB="12"
OUT_DIR="$PWD/out-$DISTRO"
DRY_RUN="0"

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]
  --distro <arch|cachyos>     Target distribution (default: arch)
  --desktop <minimal|kde|gnome> Desktop environment (default: minimal)
  --fs <ext4|btrfs>           Root filesystem (default: ext4)
  --size-gib <N>              Initial image build size in GiB (default: 12)
  --out <DIR>                 Output bundle directory
  --dry-run                   Validate tools and scripts without touching disk
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --distro)   DISTRO="$2"; shift 2 ;;
    --desktop)  DESKTOP="$2"; shift 2 ;;
    --fs)       FS_TYPE="$2"; shift 2 ;;
    --size-gib) SIZE_GIB="$2"; shift 2 ;;
    --out)      OUT_DIR="$2"; shift 2 ;;
    --dry-run)  DRY_RUN="1"; shift ;;
    -h|--help)  usage; exit 0 ;;
    *)          echo "Unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

case "$DISTRO" in
  arch)    DISTRO_NAME="Arch Linux"; KERNEL="/boot/vmlinuz-linux"; INITRD="/boot/initramfs-linux.img" ;;
  cachyos) DISTRO_NAME="CachyOS";    KERNEL="/boot/vmlinuz-linux-cachyos"; INITRD="/boot/initramfs-linux-cachyos.img" ;;
  *) echo "Unsupported --distro: $DISTRO" >&2; exit 2 ;;
esac

mapfile -t PKGS < <(grep -vE '^\s*(#|$)' "$SCRIPT_DIR/packages-minimal.txt")
if [[ "$DISTRO" == "cachyos" ]]; then
  PKGS=("${PKGS[@]/#linux$/linux-cachyos}")
fi
case "$DESKTOP" in
  kde)     PKGS+=(plasma-desktop sddm konsole dolphin) ;;
  gnome)   PKGS+=(gnome gdm) ;;
  minimal) ;;
  *) echo "Unsupported --desktop: $DESKTOP" >&2; exit 2 ;;
esac

echo "=== WinLux Bundle Builder ==="
echo "  Distro   : $DISTRO_NAME ($DISTRO)"
echo "  Desktop  : $DESKTOP"
echo "  Root FS  : $FS_TYPE (${SIZE_GIB} GiB build image)"
echo "  Packages : ${#PKGS[@]}"
echo "  Out dir  : $OUT_DIR"

if [[ "$DRY_RUN" == "1" ]]; then
  for tool in pacstrap arch-chroot grub-mkstandalone losetup zstd mkfs.ext4 mkfs.btrfs; do
    if command -v "$tool" >/dev/null 2>&1; then
      echo "  [OK]   $tool"
    else
      echo "  [MISS] $tool"
    fi
  done
  bash -n "$COMMON_DIR/winlux-loop.install"
  bash -n "$COMMON_DIR/winlux-loop.hook"
  bash -n "$COMMON_DIR/build-efi.sh"
  python3 -m py_compile "$COMMON_DIR/winlux-firstboot.py"
  echo "Dry run complete."
  exit 0
fi

if [[ "$EUID" -ne 0 ]]; then
  echo "ERROR: Building an image requires root (run with sudo)." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
RAW_IMG="$OUT_DIR/rootfs.img"
WORK_MNT="$(mktemp -d /tmp/winlux-build.XXXXXX)"
LOOP_DEV=""
cleanup() {
  set +e
  if mountpoint -q "$WORK_MNT"; then sync; umount -R "$WORK_MNT"; fi
  [[ -n "$LOOP_DEV" ]] && losetup -d "$LOOP_DEV" >/dev/null 2>&1 || true
  rmdir "$WORK_MNT" >/dev/null 2>&1 || true
}
trap cleanup EXIT

truncate -s "${SIZE_GIB}G" "$RAW_IMG"
LOOP_DEV="$(losetup -f --show "$RAW_IMG")"
if [[ "$FS_TYPE" == "btrfs" ]]; then
  mkfs.btrfs -f -L "WINLUX_${DISTRO^^}" "$LOOP_DEV"
  mount -o compress=zstd:1,noatime "$LOOP_DEV" "$WORK_MNT"
else
  mkfs.ext4 -F -O ^orphan_file -L "WINLUX_${DISTRO^^}" "$LOOP_DEV"
  mount -o noatime "$LOOP_DEV" "$WORK_MNT"
fi

pacstrap -K "$WORK_MNT" "${PKGS[@]}"
install -Dm644 "$COMMON_DIR/winlux-loop.install" "$WORK_MNT/etc/initcpio/install/winlux-loop"
install -Dm644 "$COMMON_DIR/winlux-loop.hook"    "$WORK_MNT/etc/initcpio/hooks/winlux-loop"
install -Dm755 "$COMMON_DIR/winlux-firstboot.py" "$WORK_MNT/usr/local/bin/winlux-firstboot"
install -Dm644 "$COMMON_DIR/winlux-firstboot.service" "$WORK_MNT/etc/systemd/system/winlux-firstboot.service"
mkdir -p "$WORK_MNT/etc/mkinitcpio.conf.d"
echo 'HOOKS=(base udev autodetect microcode modconf block winlux-loop filesystems fsck)' \
  > "$WORK_MNT/etc/mkinitcpio.conf.d/winlux.conf"

arch-chroot "$WORK_MNT" bash -euo pipefail -c '
  systemctl enable NetworkManager.service winlux-firstboot.service
  mkinitcpio -P
  pacman -Scc --noconfirm || true
'

sync
umount -R "$WORK_MNT"
losetup -d "$LOOP_DEV"
LOOP_DEV=""

if [[ "$FS_TYPE" == "ext4" ]]; then
  e2fsck -fy "$RAW_IMG" || true
  resize2fs -M "$RAW_IMG"
fi

ROOT_UUID="$(blkid -s UUID -o value "$RAW_IMG")"
RAW_BYTES="$(stat -c %s "$RAW_IMG")"
cat > "$OUT_DIR/winlux-manifest.json" <<EOF
{
  "version": 1,
  "distro_id": "$DISTRO",
  "distro_name": "$DISTRO_NAME",
  "root_fs": "$FS_TYPE",
  "root_uuid": "$ROOT_UUID",
  "uncompressed_bytes": $RAW_BYTES,
  "secure_boot": false,
  "kernel": "$KERNEL",
  "initramfs": "$INITRD"
}
EOF

zstd -T0 -9 --rm -f "$RAW_IMG" -o "$OUT_DIR/rootfs.img.zst"
"$COMMON_DIR/build-efi.sh" "$OUT_DIR"
echo "WinLux bundle built in $OUT_DIR"

#!/usr/bin/env bash
set -euo pipefail
# Reproducible WinLux Persistent Bundle Builder for Bazzite (OCI -> writable ext4 loop image).
# Pulls ghcr.io/ublue-os/bazzite:stable via podman, injects Dracut 95winlux-loop & winlux-firstboot.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="$(cd "$SCRIPT_DIR/../common" && pwd)"
FEDORA_MOD_DIR="$(cd "$SCRIPT_DIR/../fedora-nobara/95winlux-loop" && pwd)"

IMAGE="ghcr.io/ublue-os/bazzite:stable"
SIZE_GIB="28"
ZSTD_LEVEL="15"
OUT_DIR="$PWD/out-bazzite"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --image)      IMAGE="$2"; shift 2 ;;
    --size-gib)   SIZE_GIB="$2"; shift 2 ;;
    --zstd-level) ZSTD_LEVEL="$2"; shift 2 ;;
    --out)        OUT_DIR="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--image ghcr.io/ublue-os/bazzite:stable] [--size-gib 28] [--out DIR]"
      exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

if [[ "$EUID" -ne 0 ]]; then
  echo "ERROR: Run as root." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
RAW_IMG="$OUT_DIR/rootfs.img"
WORK_MNT="$(mktemp -d /tmp/winlux-bazzite.XXXXXX)"
LOOP_DEV=""
CID=""
cleanup() {
  set +e
  [[ -n "$CID" ]] && podman rm -f "$CID" >/dev/null 2>&1 || true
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
mkfs.ext4 -F -O ^orphan_file -L "WINLUX_BAZZITE" "$LOOP_DEV"
mount -o noatime "$LOOP_DEV" "$WORK_MNT"

podman pull "$IMAGE"
CID="$(podman create "$IMAGE")"
podman export "$CID" | tar -xpf - -C "$WORK_MNT"
podman rm -f "$CID"
CID=""

# In ostree/Bazzite OCI images /usr/local is a symlink to ../var/usrlocal
mkdir -p "$WORK_MNT/var/usrlocal/bin"
install -Dm755 "$FEDORA_MOD_DIR/module-setup.sh"      "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/module-setup.sh"
install -Dm755 "$FEDORA_MOD_DIR/winlux-loop-mount.sh" "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/winlux-loop-mount.sh"
install -Dm755 "$FEDORA_MOD_DIR/winlux-host-move.sh"  "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/winlux-host-move.sh"
install -Dm755 "$COMMON_DIR/winlux-firstboot.py"      "$WORK_MNT/usr/local/bin/winlux-firstboot"
install -Dm644 "$COMMON_DIR/winlux-firstboot.service" "$WORK_MNT/etc/systemd/system/winlux-firstboot.service"

mkdir -p "$WORK_MNT/boot"
KVER="$(ls "$WORK_MNT/usr/lib/modules" | sort -V | tail -n1)"
cp -f "$WORK_MNT/usr/lib/modules/${KVER}/vmlinuz" "$WORK_MNT/boot/vmlinuz-${KVER}"

# Disable SELinux in loop ext4 image (extracted on Ubuntu without security.selinux xattrs)
rm -f "$WORK_MNT/etc/selinux/config"
mkdir -p "$WORK_MNT/etc/selinux"
cat > "$WORK_MNT/etc/selinux/config" <<'SELINUX_EOF'
SELINUX=disabled
SELINUXTYPE=targeted
SELINUX_EOF

mount --bind /dev "$WORK_MNT/dev"
mount --bind /proc "$WORK_MNT/proc"
mount --bind /sys "$WORK_MNT/sys"

chroot "$WORK_MNT" bash -euo pipefail -c "
  systemctl enable NetworkManager.service || true
  systemctl enable bluetooth.service || true
  systemctl enable winlux-firstboot.service || true
  dracut --force --add winlux-loop '/boot/initramfs-${KVER}.img' '$KVER'
"

KERNEL="/boot/vmlinuz-${KVER}"
INITRD="/boot/initramfs-${KVER}.img"

umount -l "$WORK_MNT/sys" "$WORK_MNT/proc" "$WORK_MNT/dev" || true
sync
sleep 1
umount -R "$WORK_MNT" || umount -R -l "$WORK_MNT" || true
losetup -d "$LOOP_DEV"
LOOP_DEV=""

e2fsck -fy "$RAW_IMG" || true
resize2fs -M "$RAW_IMG"

ROOT_UUID="$(blkid -p -s UUID -o value "$RAW_IMG" 2>/dev/null || dumpe2fs -h "$RAW_IMG" 2>/dev/null | awk '/Filesystem UUID:/ {print $3}')"
RAW_BYTES="$(stat -c %s "$RAW_IMG")"
cat > "$OUT_DIR/winlux-manifest.json" <<EOF
{
  "version": 1,
  "distro_id": "bazzite",
  "distro_name": "Bazzite",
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
echo "WinLux Bazzite bundle built in $OUT_DIR"

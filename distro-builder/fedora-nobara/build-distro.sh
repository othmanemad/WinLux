#!/usr/bin/env bash
set -euo pipefail
# Reproducible WinLux Persistent Bundle Builder for Fedora 41 & Nobara 41.
# Run inside a fedora:41 container (root).

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="$(cd "$SCRIPT_DIR/../common" && pwd)"

DISTRO="fedora"
SIZE_GIB="24"
ZSTD_LEVEL="15"
OUT_DIR="$PWD/out-$DISTRO"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --distro)     DISTRO="$2"; shift 2 ;;
    --size-gib)   SIZE_GIB="$2"; shift 2 ;;
    --zstd-level) ZSTD_LEVEL="$2"; shift 2 ;;
    --out)        OUT_DIR="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 --distro <fedora|nobara> [--size-gib 24] [--out DIR]"
      exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

case "$DISTRO" in
  fedora) DISTRO_NAME="Fedora Workstation" ;;
  nobara) DISTRO_NAME="Nobara Linux" ;;
  *) echo "Unsupported --distro: $DISTRO" >&2; exit 2 ;;
esac

if [[ "$EUID" -ne 0 ]]; then
  echo "ERROR: Run as root." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
RAW_IMG="$OUT_DIR/rootfs.img"
WORK_MNT="$(mktemp -d /tmp/winlux-fed.XXXXXX)"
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
mkfs.ext4 -F -O ^orphan_file -L "WINLUX_${DISTRO^^}" "$LOOP_DEV"
mount -o noatime "$LOOP_DEV" "$WORK_MNT"

BASE_PKGS=(
  kernel systemd dracut dnf5 NetworkManager NetworkManager-wifi wpa_supplicant bluez
  linux-firmware sudo python3 curl xdg-utils firefox
  pipewire wireplumber pipewire-pulseaudio pipewire-alsa
  mesa-dri-drivers mesa-vulkan-drivers mesa-va-drivers vulkan-tools
)
if [[ "$DISTRO" == "fedora" ]]; then
  BASE_PKGS+=(
    gnome-shell gdm gnome-terminal nautilus
    gnome-control-center gnome-text-editor gnome-software xdg-desktop-portal-gnome
  )
else
  BASE_PKGS+=(
    plasma-desktop plasma-breeze breeze-gtk sddm sddm-breeze konsole dolphin
    plasma-nm plasma-pa bluedevil powerdevil kscreen
    kate ark gwenview spectacle xdg-desktop-portal-kde polkit-kde
  )
fi

dnf -y --use-host-config --installroot="$WORK_MNT" --releasever=41 --setopt=install_weak_deps=False --skip-unavailable install "${BASE_PKGS[@]}"

if [[ "$DISTRO" == "nobara" ]]; then
  # Install Nobara repos & gaming kernel if reachable
  dnf -y --use-host-config --installroot="$WORK_MNT" --releasever=41 install \
    "https://nobara-project.org/nobara-repos-41-1.noarch.rpm" || true
  dnf -y --use-host-config --installroot="$WORK_MNT" --releasever=41 upgrade --refresh || true
fi

install -Dm755 "$SCRIPT_DIR/95winlux-loop/module-setup.sh" "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/module-setup.sh"
install -Dm755 "$SCRIPT_DIR/95winlux-loop/winlux-loop-mount.sh" "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/winlux-loop-mount.sh"
install -Dm755 "$SCRIPT_DIR/95winlux-loop/winlux-host-move.sh" "$WORK_MNT/usr/lib/dracut/modules.d/95winlux-loop/winlux-host-move.sh"
install -Dm755 "$COMMON_DIR/winlux-firstboot.py" "$WORK_MNT/usr/local/bin/winlux-firstboot"
install -Dm644 "$COMMON_DIR/winlux-firstboot.service" "$WORK_MNT/etc/systemd/system/winlux-firstboot.service"

# Disable SELinux in loop ext4 image (built on Ubuntu without security.selinux xattrs)
rm -f "$WORK_MNT/etc/selinux/config"
mkdir -p "$WORK_MNT/etc/selinux"
cat > "$WORK_MNT/etc/selinux/config" <<'SELINUX_EOF'
SELINUX=disabled
SELINUXTYPE=targeted
SELINUX_EOF

mount --bind /dev "$WORK_MNT/dev"
mount --bind /proc "$WORK_MNT/proc"
mount --bind /sys "$WORK_MNT/sys"

chroot "$WORK_MNT" bash -euo pipefail -c '
  systemctl enable NetworkManager.service winlux-firstboot.service
  systemctl enable bluetooth.service || true
  if systemctl list-unit-files sddm.service >/dev/null 2>&1; then
    mkdir -p /etc/sddm.conf.d
    printf "[Theme]\nCurrent=breeze\n" > /etc/sddm.conf.d/10-winlux.conf
    systemctl enable sddm.service
  elif systemctl list-unit-files gdm.service >/dev/null 2>&1; then
    systemctl enable gdm.service
  fi
  KVER="$(ls /lib/modules | sort -V | tail -n1)"
  dracut --force --add winlux-loop "/boot/initramfs-${KVER}.img" "$KVER"
  dnf clean all || true
'

KVER="$(ls "$WORK_MNT/lib/modules" | sort -V | tail -n1)"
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
  "distro_id": "$DISTRO",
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
echo "WinLux $DISTRO bundle built in $OUT_DIR"

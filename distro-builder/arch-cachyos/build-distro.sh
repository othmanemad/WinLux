#!/usr/bin/env bash
set -euo pipefail
# Reproducible WinLux Persistent Bundle Builder for Arch Linux & CachyOS.
# Produces: rootfs.img.zst, winlux-manifest.json, winlux-grubx64.efi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="$(cd "$SCRIPT_DIR/../common" && pwd)"

DISTRO="cachyos"
DESKTOP="kde"
FS_TYPE="ext4"
SIZE_GIB="20"
ZSTD_LEVEL="15"
OUT_DIR="$PWD/out-$DISTRO"
DRY_RUN="0"

usage() {
  cat <<EOF
Usage: $(basename "$0") [options]
  --distro <arch|cachyos>       Target distribution (default: cachyos)
  --desktop <minimal|kde|gnome> Desktop environment (default: kde)
  --fs <ext4|btrfs>             Root filesystem (default: ext4)
  --size-gib <N>                Initial image build size in GiB (default: 20)
  --zstd-level <N>              Zstd compression level (default: 15)
  --out <DIR>                   Output bundle directory
  --dry-run                     Validate tools and scripts without touching disk
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --distro)     DISTRO="$2"; shift 2 ;;
    --desktop)    DESKTOP="$2"; shift 2 ;;
    --fs)         FS_TYPE="$2"; shift 2 ;;
    --size-gib)   SIZE_GIB="$2"; shift 2 ;;
    --zstd-level) ZSTD_LEVEL="$2"; shift 2 ;;
    --out)        OUT_DIR="$2"; shift 2 ;;
    --dry-run)    DRY_RUN="1"; shift ;;
    -h|--help)    usage; exit 0 ;;
    *)            echo "Unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

case "$DISTRO" in
  arch)    DISTRO_NAME="Arch Linux"; KERNEL="/boot/vmlinuz-linux";         INITRD="/boot/initramfs-linux.img" ;;
  cachyos) DISTRO_NAME="CachyOS";    KERNEL="/boot/vmlinuz-linux-cachyos"; INITRD="/boot/initramfs-linux-cachyos.img" ;;
  *) echo "Unsupported --distro: $DISTRO" >&2; exit 2 ;;
esac

mapfile -t PKGS < <(grep -vE '^\s*(#|$)' "$SCRIPT_DIR/packages-minimal.txt")
if [[ "$DISTRO" == "cachyos" ]]; then
  NEW_PKGS=()
  for p in "${PKGS[@]}"; do
    if [[ "$p" == "linux" ]]; then
      NEW_PKGS+=(linux-cachyos)
    else
      NEW_PKGS+=("$p")
    fi
  done
  PKGS=("${NEW_PKGS[@]}")
  PKGS+=(
    linux-firmware sof-firmware amd-ucode intel-ucode
    mesa vulkan-radeon vulkan-intel vulkan-mesa-layers libva-mesa-driver
    xf86-video-amdgpu xf86-video-ati xf86-video-nouveau
    wpa_supplicant iwd wireless-regdb bluez bluez-utils
    pipewire wireplumber pipewire-alsa pipewire-pulse pipewire-jack
    iptables sudo archlinux-keyring
  )
fi

case "$DESKTOP" in
  kde)
    PKGS+=(
      plasma-desktop breeze breeze-gtk kde-gtk-config
      sddm sddm-kcm
      plasma-nm plasma-pa bluedevil powerdevil kscreen kinfocenter kio-extras
      xdg-desktop-portal xdg-desktop-portal-kde polkit-kde-agent
      plasma-systemmonitor kwalletmanager
      konsole dolphin kate firefox ark gwenview spectacle discover
      xdg-utils noto-fonts noto-fonts-emoji ttf-dejavu qt6-multimedia-ffmpeg
    )
    ;;
  gnome)   PKGS+=(gnome gdm firefox) ;;
  minimal) ;;
  *) echo "Unsupported --desktop: $DESKTOP" >&2; exit 2 ;;
esac

echo "=== WinLux Persistent Bundle Builder ==="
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

enable_cachyos_repos() {
  local work="/tmp/cachyos-repo-bootstrap"
  rm -rf "$work" && mkdir -p "$work"
  pacman-key --init || true
  pacman-key --populate archlinux || true
  curl -fsSL "https://mirror.cachyos.org/cachyos-repo.tar.xz" -o "$work/cachyos-repo.tar.xz"
  tar -xf "$work/cachyos-repo.tar.xz" -C "$work"
  (cd "$work/cachyos-repo" && bash ./cachyos-repo.sh --install || true)
  if ! grep -q '^\[cachyos\]' /etc/pacman.conf; then
    pacman-key --recv-keys F3B607488DB35A47 --keyserver keyserver.ubuntu.com || true
    pacman-key --lsign-key F3B607488DB35A47 || true
    cat >> /etc/pacman.conf <<'REPO_EOF'

[cachyos]
Include = /etc/pacman.d/cachyos-mirrorlist
REPO_EOF
    if [[ ! -f /etc/pacman.d/cachyos-mirrorlist ]]; then
      echo 'Server = https://mirror.cachyos.org/repo/x86_64/$repo' > /etc/pacman.d/cachyos-mirrorlist
    fi
  fi
  pacman -Sy --noconfirm
}

if [[ "$DISTRO" == "cachyos" ]]; then
  enable_cachyos_repos
fi

mkdir -p "$OUT_DIR"
RAW_IMG="$OUT_DIR/rootfs.img"
WORK_MNT="$(mktemp -d /tmp/winlux-build.XXXXXX)"
LOOP_DEV=""
cleanup() {
  set +e
  if mountpoint -q "$WORK_MNT"; then
    sync
    umount -R "$WORK_MNT" >/dev/null 2>&1 || umount -R -l "$WORK_MNT" >/dev/null 2>&1 || true
  fi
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

if [[ "$DISTRO" == "cachyos" ]]; then
  cp -f /etc/pacman.d/cachyos-mirrorlist "$WORK_MNT/etc/pacman.d/cachyos-mirrorlist" || true
  if ! grep -q '^\[cachyos\]' "$WORK_MNT/etc/pacman.conf"; then
    cat >> "$WORK_MNT/etc/pacman.conf" <<'REPO_EOF'

[cachyos]
Include = /etc/pacman.d/cachyos-mirrorlist
REPO_EOF
  fi
fi

install -Dm644 "$COMMON_DIR/winlux-loop.install" "$WORK_MNT/etc/initcpio/install/winlux-loop"
install -Dm644 "$COMMON_DIR/winlux-loop.hook"    "$WORK_MNT/etc/initcpio/hooks/winlux-loop"
install -Dm755 "$COMMON_DIR/winlux-firstboot.py" "$WORK_MNT/usr/local/bin/winlux-firstboot"
install -Dm644 "$COMMON_DIR/winlux-firstboot.service" "$WORK_MNT/etc/systemd/system/winlux-firstboot.service"
mkdir -p "$WORK_MNT/etc/mkinitcpio.conf.d"
echo 'HOOKS=(base udev autodetect microcode modconf block winlux-loop filesystems fsck)' \
  > "$WORK_MNT/etc/mkinitcpio.conf.d/winlux.conf"

arch-chroot "$WORK_MNT" bash -euo pipefail -c '
  systemctl enable NetworkManager.service winlux-firstboot.service
  systemctl enable bluetooth.service || true
  if systemctl list-unit-files sddm.service >/dev/null 2>&1; then
    mkdir -p /etc/sddm.conf.d
    printf "[Theme]\nCurrent=breeze\n" > /etc/sddm.conf.d/10-winlux.conf
    systemctl enable sddm.service
  elif systemctl list-unit-files gdm.service >/dev/null 2>&1; then
    systemctl enable gdm.service
  fi
  pacman-key --recv-keys F3B607488DB35A47 --keyserver keyserver.ubuntu.com || true
  pacman-key --lsign-key F3B607488DB35A47 || true
  mkinitcpio -P
  pacman -Scc --noconfirm || true
  gpgconf --kill all || true
'

pkill -9 gpg-agent >/dev/null 2>&1 || true
pkill -9 dirmngr >/dev/null 2>&1 || true
sync
sleep 1
umount -R "$WORK_MNT" || umount -R -l "$WORK_MNT" || true
losetup -d "$LOOP_DEV" || true
LOOP_DEV=""
sync
sleep 1

if [[ "$FS_TYPE" == "ext4" ]]; then
  e2fsck -fy "$RAW_IMG" || true
  resize2fs -M "$RAW_IMG"
fi

ROOT_UUID="$(blkid -p -s UUID -o value "$RAW_IMG" 2>/dev/null || dumpe2fs -h "$RAW_IMG" 2>/dev/null | awk '/Filesystem UUID:/ {print $3}')"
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

zstd -T0 "-${ZSTD_LEVEL}" --rm -f "$RAW_IMG" -o "$OUT_DIR/rootfs.img.zst"
"$COMMON_DIR/build-efi.sh" "$OUT_DIR"
echo "WinLux bundle built in $OUT_DIR"

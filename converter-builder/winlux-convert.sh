#!/bin/sh
# WinLux Universal ISO-to-Persistent-Loop Converter (/init inside converter initramfs)
# Runs once on first boot, converts the user's official Linux .iso into a 100% persistent
# ext4/btrfs loop image on the Windows drive, injects winlux-loop into the distro's initramfs,
# creates the user account, rewrites ESP grub.cfg to Stage-2, and reboots into the installed OS.

export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev 2>/dev/null || mount -t tmpfs dev /dev
mkdir -p /dev/pts /run /mnt/host /mnt/iso /mnt/sfs /mnt/src /mnt/target /mnt/esp
mount -t devpts devpts /dev/pts 2>/dev/null || true
mount -t tmpfs tmpfs /run 2>/dev/null || true
[ -d /sys/firmware/efi/efivars ] && mount -t efivarfs efivarfs /sys/firmware/efi/efivars 2>/dev/null || true

LOG_FILE=""
TEST_POWEROFF="0"

log() {
  printf '%s\n' "$*"
  if [ -n "$LOG_FILE" ]; then
    printf '%s\n' "$*" >> "$LOG_FILE" 2>/dev/null || true
  fi
}

fail_and_halt() {
  log ""
  log "============================================================"
  log "WINLUX CONVERTER ERROR: $*"
  log "============================================================"
  if [ -n "$LOG_FILE" ]; then
    log "Full log saved to: $LOG_FILE"
  fi
  sync
  if [ "$TEST_POWEROFF" = "1" ]; then
    log "WINLUX_TEST_RESULT=FAIL"
    poweroff -f
  fi
  log "Press Enter to reboot back to Windows, or type 'sh' for a debug shell."
  read -r ans || true
  if [ "$ans" = "sh" ]; then
    exec /bin/sh
  fi
  reboot -f
}

_mount_host() {
  _dev="$1"
  _mnt="$2"
  mount -t ntfs3 -o rw,noatime,iocharset=utf8 "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -t ntfs3 -o rw,force,noatime,iocharset=utf8 "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -t exfat -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -t vfat -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  return 1
}

log "============================================================"
log "  WinLux Local ISO-to-Persistent Converter"
log "  Converting your official Linux .iso into a persistent OS"
log "============================================================"

HOST_UUID=""
CONVERT_REL=""
for arg in $(cat /proc/cmdline); do
  case "$arg" in
    winlux_host_uuid=*)     HOST_UUID="${arg#winlux_host_uuid=}" ;;
    winlux_convert=*)       CONVERT_REL="$(printf '%s' "${arg#winlux_convert=}" | sed 's/%20/ /g')" ;;
    winlux_test_poweroff=1) TEST_POWEROFF="1" ;;
  esac
done

log "[1/7] Loading storage and filesystem kernel modules..."
for mod in \
  virtio_pci virtio_blk virtio_scsi \
  nvme nvme_core ahci libahci sd_mod sr_mod vmd \
  xhci_hcd xhci_pci ehci_hcd ehci_pci ohci_hcd usb_storage uas \
  usbhid hid_generic hid_multitouch \
  loop iso9660 udf squashfs overlay ext4 btrfs ntfs3 exfat vfat nls_utf8 nls_cp437 nls_iso8859_1 \
  efivarfs simpledrm; do
  modprobe "$mod" 2>/dev/null || true
done

# Give NVMe / USB block devices a moment to settle
sleep 2

[ -n "$CONVERT_REL" ] || fail_and_halt "Missing winlux_convert= kernel parameter."

log "[2/7] Locating Windows host partition (UUID=${HOST_UUID:-any})..."
TARGET_NORM="$(printf '%s' "$HOST_UUID" | tr '[:upper:]' '[:lower:]' | tr -d '-')"
HOST_DEV=""
i=0
while [ "$i" -lt 30 ]; do
  if [ -n "$HOST_UUID" ]; then
    HOST_DEV="$(blkid -U "$HOST_UUID" 2>/dev/null || true)"
    [ -z "$HOST_DEV" ] && HOST_DEV="$(blkid -t PARTUUID="$HOST_UUID" -o device 2>/dev/null | head -n1 || true)"
    if [ -z "$HOST_DEV" ]; then
      for cand in $(blkid -o device 2>/dev/null); do
        u_raw="$(blkid -s UUID -o value "$cand" 2>/dev/null || true)"
        u_norm="$(printf '%s' "$u_raw" | tr '[:upper:]' '[:lower:]' | tr -d '-')"
        if [ -n "$u_norm" ] && [ "$u_norm" = "$TARGET_NORM" ]; then
          HOST_DEV="$cand"
          break
        fi
      done
    fi
  fi
  [ -n "$HOST_DEV" ] && break
  sleep 0.5
  i=$((i + 1))
done

if [ -z "$HOST_DEV" ]; then
  log "  UUID not matched directly; scanning all partitions for ${CONVERT_REL}..."
  for cand in $(blkid -o device 2>/dev/null); do
    if _mount_host "$cand" /mnt/host; then
      if [ -f "/mnt/host${CONVERT_REL}" ]; then
        HOST_DEV="$cand"
        break
      fi
      umount /mnt/host 2>/dev/null || true
    fi
  done
fi

[ -n "$HOST_DEV" ] || fail_and_halt "Could not locate Windows partition containing ${CONVERT_REL}."

if ! grep -q " /mnt/host " /proc/mounts 2>/dev/null; then
  _mount_host "$HOST_DEV" /mnt/host || fail_and_halt "Failed to mount host partition ${HOST_DEV}."
fi

CONVERT_JSON="/mnt/host${CONVERT_REL}"
[ -f "$CONVERT_JSON" ] || fail_and_halt "convert.json not found at ${CONVERT_JSON}."

INSTALL_DIR="$(dirname "$CONVERT_JSON")"
LOG_FILE="${INSTALL_DIR}/convert.log"
: > "$LOG_FILE" 2>/dev/null || true
log "Mounted host ${HOST_DEV} at /mnt/host"
log "Reading config: ${CONVERT_JSON}"

DISTRO_ID="$(jq -r '.distro_id // "linux"' "$CONVERT_JSON")"
DISTRO_NAME="$(jq -r '.distro_name // "Linux"' "$CONVERT_JSON")"
ISO_REL="$(jq -r '.iso_rel_path // empty' "$CONVERT_JSON")"
LOOP_REL="$(jq -r '.loop_rel_path // empty' "$CONVERT_JSON")"
ROOT_FS="$(jq -r '.root_fs // "ext4"' "$CONVERT_JSON")"
EFI_DIR="$(jq -r '.efi_dir // ("WinLux-" + (.distro_id // "linux"))' "$CONVERT_JSON")"
DELETE_ISO="$(jq -r '.delete_iso_after // false' "$CONVERT_JSON")"
HOST_UUID_CFG="$(jq -r '.host_uuid // empty' "$CONVERT_JSON")"
[ -n "$HOST_UUID_CFG" ] && HOST_UUID="$HOST_UUID_CFG"

USERNAME="$(jq -r '.linux.username // "linuxuser"' "$CONVERT_JSON")"
PASSWORD="$(jq -r '.linux.password // "winlux"' "$CONVERT_JSON")"
HOSTNAME="$(jq -r '.linux.hostname // "winlux-linux"' "$CONVERT_JSON")"
TIMEZONE="$(jq -r '.linux.timezone // "UTC"' "$CONVERT_JSON")"
KEYMAP="$(jq -r '.linux.keymap // "us"' "$CONVERT_JSON")"
AUTOLOGIN="$(jq -r '.linux.autologin // true' "$CONVERT_JSON")"

[ -n "$ISO_REL" ] || fail_and_halt "convert.json missing iso_rel_path."
[ -n "$LOOP_REL" ] || fail_and_halt "convert.json missing loop_rel_path."

ISO_FILE="/mnt/host${ISO_REL}"
LOOP_FILE="/mnt/host${LOOP_REL}"
[ -f "$ISO_FILE" ] || fail_and_halt "Official ISO not found at ${ISO_FILE}."
[ -f "$LOOP_FILE" ] || fail_and_halt "Pre-allocated loop image not found at ${LOOP_FILE}."

log "  Distro    : ${DISTRO_NAME} (${DISTRO_ID})"
log "  ISO       : ${ISO_FILE}"
log "  Target IMG: ${LOOP_FILE} (${ROOT_FS})"

log "[3/7] Mounting official ISO and formatting target ${ROOT_FS} image..."
mount -o loop,ro "$ISO_FILE" /mnt/iso || fail_and_halt "Failed to loop-mount ${ISO_FILE}."

LOOP_DEV="$(losetup -f --show "$LOOP_FILE")"
[ -n "$LOOP_DEV" ] || fail_and_halt "losetup failed for ${LOOP_FILE}."

LABEL="WINLUX_$(printf '%s' "$DISTRO_ID" | tr '[:lower:]' '[:upper:]' | tr -cd 'A-Z0-9_' | cut -c1-9)"
if [ "$ROOT_FS" = "btrfs" ]; then
  mkfs.btrfs -f -L "$LABEL" "$LOOP_DEV" >> "$LOG_FILE" 2>&1 || fail_and_halt "mkfs.btrfs failed."
  mount -o compress=zstd:1,noatime "$LOOP_DEV" /mnt/target || fail_and_halt "mount btrfs target failed."
else
  ROOT_FS="ext4"
  mkfs.ext4 -F -O ^orphan_file -L "$LABEL" "$LOOP_DEV" >> "$LOG_FILE" 2>&1 || fail_and_halt "mkfs.ext4 failed."
  mount -o noatime "$LOOP_DEV" /mnt/target || fail_and_halt "mount ext4 target failed."
fi

ROOT_UUID="$(blkid -s UUID -o value "$LOOP_DEV" 2>/dev/null || dumpe2fs -h "$LOOP_DEV" 2>/dev/null | awk '/Filesystem UUID:/ {print $3}')"
[ -n "$ROOT_UUID" ] || fail_and_halt "Could not read filesystem UUID of ${LOOP_DEV}."
log "  Formatted ${LOOP_DEV} as ${ROOT_FS} (UUID=${ROOT_UUID})"

log "[4/7] Extracting official Linux root filesystem (this takes 1-2 minutes)..."
UNPACKED="0"

# Case 1: Fedora / Nobara LiveOS/squashfs.img
if [ -f /mnt/iso/LiveOS/squashfs.img ]; then
  log "  Detected Fedora/Nobara LiveOS/squashfs.img layout"
  mount -o loop,ro /mnt/iso/LiveOS/squashfs.img /mnt/sfs || fail_and_halt "Mount LiveOS/squashfs.img failed."
  if [ -f /mnt/sfs/LiveOS/rootfs.img ]; then
    mount -o loop,ro /mnt/sfs/LiveOS/rootfs.img /mnt/src || fail_and_halt "Mount LiveOS/rootfs.img failed."
    rsync -aHAX --info=progress2 /mnt/src/ /mnt/target/ || fail_and_halt "rsync from LiveOS/rootfs.img failed."
    umount /mnt/src 2>/dev/null || true
  else
    rsync -aHAX --info=progress2 /mnt/sfs/ /mnt/target/ || fail_and_halt "rsync from LiveOS/squashfs.img failed."
  fi
  umount /mnt/sfs 2>/dev/null || true
  UNPACKED="1"
fi

# Case 2: Ubuntu 24.04+ layered casper squashfs (minimal -> minimal.standard)
if [ "$UNPACKED" = "0" ] && [ -f /mnt/iso/casper/minimal.squashfs ]; then
  log "  Detected Ubuntu 24.04+ layered casper squashfs layout"
  unsquashfs -f -d /mnt/target /mnt/iso/casper/minimal.squashfs || fail_and_halt "unsquashfs minimal.squashfs failed."
  if [ -f /mnt/iso/casper/minimal.standard.squashfs ]; then
    unsquashfs -f -d /mnt/target /mnt/iso/casper/minimal.standard.squashfs || fail_and_halt "unsquashfs minimal.standard.squashfs failed."
  fi
  if [ -f /mnt/iso/casper/minimal.standard.en.squashfs ]; then
    unsquashfs -f -d /mnt/target /mnt/iso/casper/minimal.standard.en.squashfs || true
  fi
  UNPACKED="1"
fi

# Case 3: Classic Casper (Ubuntu 22.04 / Linux Mint / Pop!_OS)
if [ "$UNPACKED" = "0" ] && [ -f /mnt/iso/casper/filesystem.squashfs ]; then
  log "  Detected Casper filesystem.squashfs layout"
  unsquashfs -f -d /mnt/target /mnt/iso/casper/filesystem.squashfs || fail_and_halt "unsquashfs casper/filesystem.squashfs failed."
  UNPACKED="1"
fi

# Case 4: Arch / CachyOS / EndeavourOS / Garuda / Manjaro
if [ "$UNPACKED" = "0" ]; then
  AIROOTFS="$(find /mnt/iso -maxdepth 3 -type f -name 'airootfs.sfs' 2>/dev/null | head -n1 || true)"
  if [ -n "$AIROOTFS" ]; then
    log "  Detected Arch/CachyOS layout: ${AIROOTFS}"
    unsquashfs -f -d /mnt/target "$AIROOTFS" || fail_and_halt "unsquashfs ${AIROOTFS} failed."
    UNPACKED="1"
  else
    ROOTSFS="$(find /mnt/iso -maxdepth 3 -type f -name 'rootfs.sfs' 2>/dev/null | head -n1 || true)"
    if [ -n "$ROOTSFS" ]; then
      log "  Detected Manjaro/Calamares multi-sfs layout: ${ROOTSFS}"
      unsquashfs -f -d /mnt/target "$ROOTSFS" || fail_and_halt "unsquashfs ${ROOTSFS} failed."
      DESKTOPSFS="$(dirname "$ROOTSFS")/desktopfs.sfs"
      [ -f "$DESKTOPSFS" ] && unsquashfs -f -d /mnt/target "$DESKTOPSFS" || true
      UNPACKED="1"
    fi
  fi
fi

# Case 5: Debian Live
if [ "$UNPACKED" = "0" ] && [ -f /mnt/iso/live/filesystem.squashfs ]; then
  log "  Detected Debian Live layout"
  unsquashfs -f -d /mnt/target /mnt/iso/live/filesystem.squashfs || fail_and_halt "unsquashfs live/filesystem.squashfs failed."
  UNPACKED="1"
fi

# Case 6: Generic largest .squashfs / .sfs fallback
if [ "$UNPACKED" = "0" ]; then
  BIG_SFS="$(find /mnt/iso -maxdepth 4 -type f \( -name '*.squashfs' -o -name '*.sfs' \) -exec ls -S {} + 2>/dev/null | head -n1 || true)"
  [ -n "$BIG_SFS" ] || fail_and_halt "Could not locate a squashfs root filesystem inside ${ISO_FILE}."
  log "  Detected generic squashfs: ${BIG_SFS}"
  unsquashfs -f -d /mnt/target "$BIG_SFS" || fail_and_halt "unsquashfs ${BIG_SFS} failed."
  UNPACKED="1"
fi

log "[5/7] Configuring kernel, initramfs (winlux-loop), and Linux account..."
mkdir -p /mnt/target/boot /mnt/target/mnt/host /mnt/target/etc /mnt/target/dev /mnt/target/proc /mnt/target/sys /mnt/target/run

# Detect kernel version from /usr/lib/modules or /lib/modules
KVER=""
for mdir in /mnt/target/usr/lib/modules /mnt/target/lib/modules; do
  if [ -d "$mdir" ]; then
    KVER="$(ls "$mdir" 2>/dev/null | sort -V | tail -n1 || true)"
    [ -n "$KVER" ] && break
  fi
done
log "  Detected kernel version in target: ${KVER:-unknown}"

# Ensure a kernel binary exists inside /mnt/target/boot/
EXISTING_VMLINUZ="$(find /mnt/target/boot -maxdepth 1 \( -type f -o -type l \) -name 'vmlinuz*' 2>/dev/null | sort -V | tail -n1 || true)"
if [ -z "$EXISTING_VMLINUZ" ]; then
  if [ -n "$KVER" ] && [ -f "/mnt/target/usr/lib/modules/${KVER}/vmlinuz" ]; then
    cp -f "/mnt/target/usr/lib/modules/${KVER}/vmlinuz" "/mnt/target/boot/vmlinuz-${KVER}"
  else
    ISO_VMLINUZ="$(find /mnt/iso -maxdepth 4 -type f -name 'vmlinuz*' 2>/dev/null | head -n1 || true)"
    if [ -n "$ISO_VMLINUZ" ]; then
      KNAME="$(basename "$ISO_VMLINUZ")"
      case "$KNAME" in
        vmlinuz) [ -n "$KVER" ] && KNAME="vmlinuz-${KVER}" ;;
      esac
      cp -f "$ISO_VMLINUZ" "/mnt/target/boot/${KNAME}"
      log "  Copied kernel from ISO: ${ISO_VMLINUZ} -> /boot/${KNAME}"
    fi
  fi
fi

# Strip live-CD installer autostart & live-only configs
for pat in calamares ubiquity anaconda liveinst ubuntu-desktop-installer cachyos-live; do
  rm -f /mnt/target/etc/xdg/autostart/*${pat}*.desktop 2>/dev/null || true
  rm -f /mnt/target/home/*/Desktop/*${pat}*.desktop 2>/dev/null || true
done
rm -f /mnt/target/etc/mkinitcpio.conf.d/archiso.conf 2>/dev/null || true
rm -f /mnt/target/etc/systemd/system/getty@tty1.service.d/autologin.conf 2>/dev/null || true
rm -f /mnt/target/etc/sddm.conf.d/autologin.conf /mnt/target/etc/sddm.conf.d/kde_settings.conf 2>/dev/null || true

# Disable SELinux on Fedora/Nobara/Bazzite loop images (unlabeled ext4)
USE_SELINUX_ZERO="0"
if [ -d /mnt/target/etc/selinux ] || [ "$DISTRO_ID" = "fedora" ] || [ "$DISTRO_ID" = "nobara" ] || [ "$DISTRO_ID" = "bazzite" ]; then
  USE_SELINUX_ZERO="1"
  rm -f /mnt/target/etc/selinux/config
  mkdir -p /mnt/target/etc/selinux
  printf 'SELINUX=disabled\nSELINUXTYPE=targeted\n' > /mnt/target/etc/selinux/config
fi

# Write clean /etc/fstab for loop root
cat > /mnt/target/etc/fstab <<EOF
# Generated by WinLux Local ISO-to-Persistent Converter
UUID=${ROOT_UUID}  /  ${ROOT_FS}  rw,noatime  0  1
EOF

# Write hostname, timezone, keymap
printf '%s\n' "$HOSTNAME" > /mnt/target/etc/hostname
if [ -e "/mnt/target/usr/share/zoneinfo/${TIMEZONE}" ]; then
  ln -sf "/usr/share/zoneinfo/${TIMEZONE}" /mnt/target/etc/localtime
fi
printf 'KEYMAP=%s\n' "$KEYMAP" > /mnt/target/etc/vconsole.conf

# Bind-mount virtual filesystems for chroot
mount --bind /dev /mnt/target/dev
mount --bind /dev/pts /mnt/target/dev/pts 2>/dev/null || true
mount --bind /proc /mnt/target/proc
mount --bind /sys /mnt/target/sys
mount --bind /run /mnt/target/run 2>/dev/null || true

# Install winlux-loop hook matching the target distro's initramfs generator and rebuild initramfs
if [ -x /mnt/target/usr/bin/mkinitcpio ] || [ -x /mnt/target/sbin/mkinitcpio ]; then
  log "  Injecting winlux-loop hook for mkinitcpio (Arch/CachyOS)..."
  mkdir -p /mnt/target/etc/initcpio/install /mnt/target/etc/initcpio/hooks /mnt/target/etc/mkinitcpio.conf.d
  cp -f /opt/winlux/hooks/arch/winlux-loop.install /mnt/target/etc/initcpio/install/winlux-loop
  cp -f /opt/winlux/hooks/arch/winlux-loop.hook    /mnt/target/etc/initcpio/hooks/winlux-loop
  printf 'HOOKS=(base udev autodetect microcode modconf block winlux-loop filesystems fsck)\n' \
    > /mnt/target/etc/mkinitcpio.conf.d/99-winlux.conf
  chroot /mnt/target /bin/sh -c '
    if ls /etc/mkinitcpio.d/*.preset >/dev/null 2>&1; then
      mkinitcpio -P || true
    fi
  ' >> "$LOG_FILE" 2>&1 || true
  if [ -z "$(find /mnt/target/boot -maxdepth 1 -name 'initramfs-*.img' ! -name '*-fallback.img' 2>/dev/null)" ] && [ -n "$KVER" ]; then
    log "  Generating explicit mkinitcpio image for ${KVER}..."
    chroot /mnt/target mkinitcpio -k "$KVER" -g "/boot/initramfs-${KVER}.img" >> "$LOG_FILE" 2>&1 \
      || fail_and_halt "mkinitcpio failed for kernel ${KVER}."
  fi
elif [ -x /mnt/target/usr/sbin/update-initramfs ] || [ -x /mnt/target/sbin/update-initramfs ]; then
  log "  Injecting winlux-loop hook for initramfs-tools (Ubuntu/Debian/Mint)..."
  mkdir -p /mnt/target/etc/initramfs-tools/hooks \
           /mnt/target/etc/initramfs-tools/scripts/local-top \
           /mnt/target/etc/initramfs-tools/scripts/local-bottom
  cp -f /opt/winlux/hooks/debian/winlux-loop-initramfs.hook /mnt/target/etc/initramfs-tools/hooks/winlux-loop
  cp -f /opt/winlux/hooks/debian/winlux-loop-localtop.sh    /mnt/target/etc/initramfs-tools/scripts/local-top/winlux-loop
  cp -f /opt/winlux/hooks/debian/winlux-host-move.sh        /mnt/target/etc/initramfs-tools/scripts/local-bottom/winlux-host-move
  chmod 755 /mnt/target/etc/initramfs-tools/hooks/winlux-loop \
            /mnt/target/etc/initramfs-tools/scripts/local-top/winlux-loop \
            /mnt/target/etc/initramfs-tools/scripts/local-bottom/winlux-host-move
  for m in ntfs3 exfat vfat loop; do
    grep -qx "$m" /mnt/target/etc/initramfs-tools/modules 2>/dev/null || echo "$m" >> /mnt/target/etc/initramfs-tools/modules
  done
  chroot /mnt/target /bin/sh -c 'update-initramfs -c -k all || update-initramfs -u -k all' >> "$LOG_FILE" 2>&1 \
    || fail_and_halt "update-initramfs failed."
elif [ -x /mnt/target/usr/bin/dracut ] || [ -x /mnt/target/sbin/dracut ]; then
  log "  Injecting winlux-loop module for dracut (Fedora/Nobara)..."
  mkdir -p /mnt/target/usr/lib/dracut/modules.d/95winlux-loop
  cp -f /opt/winlux/hooks/fedora/module-setup.sh      /mnt/target/usr/lib/dracut/modules.d/95winlux-loop/module-setup.sh
  cp -f /opt/winlux/hooks/fedora/winlux-loop-mount.sh /mnt/target/usr/lib/dracut/modules.d/95winlux-loop/winlux-loop-mount.sh
  cp -f /opt/winlux/hooks/fedora/winlux-host-move.sh  /mnt/target/usr/lib/dracut/modules.d/95winlux-loop/winlux-host-move.sh
  chmod 755 /mnt/target/usr/lib/dracut/modules.d/95winlux-loop/*.sh
  [ -n "$KVER" ] || fail_and_halt "dracut requires a kernel version in /lib/modules."
  chroot /mnt/target dracut --force --add winlux-loop "/boot/initramfs-${KVER}.img" "$KVER" >> "$LOG_FILE" 2>&1 \
    || fail_and_halt "dracut failed for kernel ${KVER}."
else
  fail_and_halt "Target OS has none of mkinitcpio, update-initramfs, or dracut."
fi

# Create real Linux user account, password, sudoers, and graphical autologin
log "  Provisioning Linux user '${USERNAME}'..."
chroot /mnt/target /bin/sh -s "$USERNAME" "$PASSWORD" "$AUTOLOGIN" <<'CHROOT_EOF' >> "$LOG_FILE" 2>&1
USER_NAME="$1"
USER_PASS="$2"
AUTO_LOGIN="$3"
[ -n "$USER_PASS" ] || USER_PASS="winlux"

GROUPS=""
for g in wheel sudo video audio input network lp plugdev storage render; do
  if grep -q "^${g}:" /etc/group 2>/dev/null; then
    GROUPS="${GROUPS:+${GROUPS},}${g}"
  fi
done

if ! id "$USER_NAME" >/dev/null 2>&1; then
  SHELL_BIN="/bin/bash"
  [ -x "$SHELL_BIN" ] || SHELL_BIN="/bin/sh"
  if [ -n "$GROUPS" ]; then
    useradd -m -s "$SHELL_BIN" -G "$GROUPS" "$USER_NAME"
  else
    useradd -m -s "$SHELL_BIN" "$USER_NAME"
  fi
fi

printf '%s:%s\n' "$USER_NAME" "$USER_PASS" | chpasswd

mkdir -p /etc/sudoers.d
printf '%%wheel ALL=(ALL:ALL) ALL\n%%sudo ALL=(ALL:ALL) ALL\n' > /etc/sudoers.d/10-winlux
chmod 440 /etc/sudoers.d/10-winlux

if command -v systemctl >/dev/null 2>&1; then
  for svc in NetworkManager.service bluetooth.service sddm.service gdm.service gdm3.service lightdm.service; do
    systemctl enable "$svc" 2>/dev/null || true
  done
fi

if [ "$AUTO_LOGIN" = "true" ]; then
  # SDDM autologin
  if [ -d /etc/sddm.conf.d ] || [ -x /usr/bin/sddm ]; then
    mkdir -p /etc/sddm.conf.d
    SESS=""
    for p in plasma plasmawayland gnome gnome-wayland gnome-xorg cinnamon xfce; do
      if [ -f "/usr/share/wayland-sessions/${p}.desktop" ] || [ -f "/usr/share/xsessions/${p}.desktop" ]; then
        SESS="$p"; break
      fi
    done
    [ -n "$SESS" ] || SESS="plasma"
    printf '[Autologin]\nUser=%s\nSession=%s\n' "$USER_NAME" "$SESS" > /etc/sddm.conf.d/20-winlux-autologin.conf
  fi
  # GDM / GDM3 autologin
  for gdmdir in /etc/gdm /etc/gdm3; do
    if [ -d "$gdmdir" ]; then
      CONF="${gdmdir}/custom.conf"
      [ -f "$CONF" ] || printf '[daemon]\n' > "$CONF"
      grep -vE '^\s*#?\s*(AutomaticLoginEnable|AutomaticLogin)\s*=' "$CONF" > "${CONF}.tmp" || true
      awk -v u="$USER_NAME" '
        { print }
        /^\[daemon\]/ && !done { print "AutomaticLoginEnable=True"; print "AutomaticLogin=" u; done=1 }
      ' "${CONF}.tmp" > "$CONF"
      rm -f "${CONF}.tmp"
    fi
  done
  # LightDM autologin (Linux Mint / Xfce)
  if [ -d /etc/lightdm ]; then
    mkdir -p /etc/lightdm/lightdm.conf.d
    printf '[Seat:*]\nautologin-user=%s\nautologin-user-timeout=0\n' "$USER_NAME" \
      > /etc/lightdm/lightdm.conf.d/20-winlux-autologin.conf
  fi
fi
CHROOT_EOF

# Stage optional post-install script if configured in convert.json
PI_REL="$(jq -r '.post_install.relative_path // empty' "$CONVERT_JSON")"
if [ -n "$PI_REL" ] && [ -f "${INSTALL_DIR}/${PI_REL}" ]; then
  PI_NAME="$(jq -r '.post_install.filename // "post-install.sh"' "$CONVERT_JSON")"
  PI_INTERP="$(jq -r '.post_install.interpreter // "bash"' "$CONVERT_JSON")"
  PI_RUNAS="$(jq -r '.post_install.run_as // "user"' "$CONVERT_JSON")"
  PI_AUTO="$(jq -r '.post_install.auto_run // true' "$CONVERT_JSON")"
  mkdir -p /mnt/target/usr/local/share/winlux/post-install /mnt/target/usr/local/bin
  tr -d '\r' < "${INSTALL_DIR}/${PI_REL}" > "/mnt/target/usr/local/share/winlux/post-install/${PI_NAME}"
  chmod 755 "/mnt/target/usr/local/share/winlux/post-install/${PI_NAME}"
  cat > /mnt/target/usr/local/bin/winlux-run-postinstall <<PI_EOF
#!/usr/bin/env sh
exec ${PI_INTERP} "/usr/local/share/winlux/post-install/${PI_NAME}" "\$@"
PI_EOF
  chmod 755 /mnt/target/usr/local/bin/winlux-run-postinstall
  if [ "$PI_AUTO" = "true" ] && [ "$PI_RUNAS" = "root" ]; then
    mkdir -p /mnt/target/etc/systemd/system
    cat > /mnt/target/etc/systemd/system/winlux-postinstall.service <<SVC_EOF
[Unit]
Description=WinLux Post-Install Script (${PI_NAME})
After=network-online.target
Wants=network-online.target
ConditionPathExists=!/var/lib/winlux/postinstall-done
[Service]
Type=oneshot
ExecStart=/bin/sh -c '/usr/local/bin/winlux-run-postinstall && mkdir -p /var/lib/winlux && touch /var/lib/winlux/postinstall-done'
[Install]
WantedBy=multi-user.target
SVC_EOF
    chroot /mnt/target systemctl enable winlux-postinstall.service 2>/dev/null || true
  fi
fi

# Scrub plaintext password from convert.json on the Windows drive immediately
jq 'if .linux then del(.linux.password) else . end' "$CONVERT_JSON" > "${CONVERT_JSON}.tmp" 2>/dev/null \
  && mv -f "${CONVERT_JSON}.tmp" "$CONVERT_JSON" || true

# Detect final kernel and initramfs inside /mnt/target/boot
FINAL_KERNEL="$(find /mnt/target/boot -maxdepth 1 \( -type f -o -type l \) -name 'vmlinuz*' 2>/dev/null | sort -V | tail -n1 || true)"
FINAL_INITRD="$(find /mnt/target/boot -maxdepth 1 \( -type f -o -type l \) \( -name 'initramfs-*.img' -o -name 'initrd.img*' \) ! -name '*-fallback.img' 2>/dev/null | sort -V | tail -n1 || true)"
[ -z "$FINAL_INITRD" ] && FINAL_INITRD="$(find /mnt/target/boot -maxdepth 1 \( -type f -o -type l \) \( -name 'initramfs*' -o -name 'initrd*' \) 2>/dev/null | sort -V | tail -n1 || true)"

[ -n "$FINAL_KERNEL" ] || fail_and_halt "No kernel (/boot/vmlinuz*) found in converted OS."
[ -n "$FINAL_INITRD" ] || fail_and_halt "No initramfs (/boot/initramfs* or /boot/initrd*) found in converted OS."

KERNEL_BOOT="/boot/$(basename "$FINAL_KERNEL")"
INITRD_BOOT="/boot/$(basename "$FINAL_INITRD")"
log "  Final boot files: kernel=${KERNEL_BOOT}, initrd=${INITRD_BOOT}"

# Unmount target chroot cleanly
umount -l /mnt/target/run 2>/dev/null || true
umount -l /mnt/target/sys 2>/dev/null || true
umount -l /mnt/target/proc 2>/dev/null || true
umount -l /mnt/target/dev/pts 2>/dev/null || true
umount -l /mnt/target/dev 2>/dev/null || true
sync
umount /mnt/target || umount -l /mnt/target || true
losetup -d "$LOOP_DEV" 2>/dev/null || true
umount /mnt/iso 2>/dev/null || true

log "[6/7] Updating UEFI GRUB configuration (Stage 1 -> Stage 2 persistent boot)..."
SELINUX_OPT=""
[ "$USE_SELINUX_ZERO" = "1" ] && SELINUX_OPT=" selinux=0"
EXTRA_CMDLINE=""
[ "$TEST_POWEROFF" = "1" ] && EXTRA_CMDLINE=" console=ttyS0"
LOOP_ARG="$(printf '%s' "$LOOP_REL" | sed 's/ /%20/g')"

STAGE2_CFG="$(cat <<GRUB_EOF
insmod part_gpt
insmod part_msdos
insmod fat
insmod exfat
insmod ntfs
insmod ext2
insmod btrfs
insmod loopback
insmod all_video
set gfxpayload=keep
set timeout=3
set default=0

menuentry "WinLux - ${DISTRO_NAME} (Persistent)" {
  search --no-floppy --fs-uuid --set=host ${HOST_UUID}
  if [ -z "\$host" ]; then search --no-floppy --file --set=host "${LOOP_REL}"; fi
  loopback loop0 "(\$host)${LOOP_REL}"
  set root=(loop0)
  linux ${KERNEL_BOOT} root=UUID=${ROOT_UUID} winlux_host_uuid=${HOST_UUID} winlux_loop=${LOOP_ARG} winlux_root_fs=${ROOT_FS}${SELINUX_OPT}${EXTRA_CMDLINE} rw quiet
  initrd ${INITRD_BOOT}
}

menuentry "Return to Windows Boot Manager" {
  search --no-floppy --file --set=win_esp /EFI/Microsoft/Boot/bootmgfw.efi
  chainloader (\$win_esp)/EFI/Microsoft/Boot/bootmgfw.efi
}
GRUB_EOF
)"

ESP_FOUND="0"
for part in $(blkid -t TYPE=vfat -o device 2>/dev/null); do
  if mount -t vfat -o rw "$part" /mnt/esp 2>/dev/null; then
    if [ -f "/mnt/esp/EFI/${EFI_DIR}/grub.cfg" ] || [ -f "/mnt/esp/EFI/BOOT/grub.cfg" ]; then
      if [ -f "/mnt/esp/EFI/${EFI_DIR}/grub.cfg" ]; then
        printf '%s\n' "$STAGE2_CFG" > "/mnt/esp/EFI/${EFI_DIR}/grub.cfg"
        log "  Updated /EFI/${EFI_DIR}/grub.cfg on ${part}"
      fi
      if [ -f "/mnt/esp/EFI/BOOT/grub.cfg" ]; then
        printf '%s\n' "$STAGE2_CFG" > "/mnt/esp/EFI/BOOT/grub.cfg"
        log "  Updated /EFI/BOOT/grub.cfg on ${part}"
      fi
      ESP_FOUND="1"
      sync
      umount /mnt/esp 2>/dev/null || true
      break
    fi
    umount /mnt/esp 2>/dev/null || true
  fi
done
[ "$ESP_FOUND" = "1" ] || fail_and_halt "Could not locate ESP containing /EFI/${EFI_DIR}/grub.cfg."

# Save backup copy of grub.cfg and completion marker in Windows install dir
printf '%s\n' "$STAGE2_CFG" > "${INSTALL_DIR}/grub.cfg"
cat > "${INSTALL_DIR}/convert-done.json" <<DONE_EOF
{
  "status": "ok",
  "distro_id": "${DISTRO_ID}",
  "root_fs": "${ROOT_FS}",
  "root_uuid": "${ROOT_UUID}",
  "kernel": "${KERNEL_BOOT}",
  "initramfs": "${INITRD_BOOT}"
}
DONE_EOF

if [ "$DELETE_ISO" = "true" ] && [ -f "$ISO_FILE" ]; then
  log "  Deleting temporary ISO copy to reclaim space..."
  rm -f "$ISO_FILE" || true
fi

# Point UEFI BootNext back to this same WinLux entry so reboot enters the new persistent Linux immediately
if command -v efibootmgr >/dev/null 2>&1; then
  CUR_BOOT="$(efibootmgr 2>/dev/null | awk '/^BootCurrent:/ {print $2}')"
  if [ -n "$CUR_BOOT" ]; then
    efibootmgr -n "$CUR_BOOT" >/dev/null 2>&1 && log "  Set UEFI BootNext=${CUR_BOOT} for immediate boot into ${DISTRO_NAME}" || true
  fi
fi

log "[7/7] Conversion complete! All files, apps, and settings will now persist."
log "WINLUX_TEST_RESULT=CONVERSION_OK"
sync
umount /mnt/host 2>/dev/null || umount -l /mnt/host 2>/dev/null || true
sync

if [ "$TEST_POWEROFF" = "1" ]; then
  poweroff -f
fi
sleep 2
reboot -f

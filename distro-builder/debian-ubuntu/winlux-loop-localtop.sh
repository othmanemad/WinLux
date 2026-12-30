#!/bin/sh
PREREQ=""
prereqs() { echo "$PREREQ"; }
case "${1:-}" in
  prereqs) prereqs; exit 0 ;;
esac

. /scripts/functions

_winlux_mount_host() {
  _dev="$1"
  _mnt="$2"
  # Never force-mount dirty NTFS or delete hiberfil.sys — protect Windows data & hibernation state.
  mount -t ntfs3 -o rw,noatime,iocharset=utf8 "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -t ntfs3 -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  if command -v ntfs-3g >/dev/null 2>&1; then
    modprobe fuse 2>/dev/null || true
    ntfs-3g -o rw,big_writes "$_dev" "$_mnt" 2>/dev/null && return 0
  fi
  mount -t exfat -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -t vfat  -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  mount -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
  return 1
}

HOST_UUID=""
LOOP_REL=""
ROOT_FS="ext4"
for x in $(cat /proc/cmdline); do
  case "$x" in
    winlux_host_uuid=*) HOST_UUID="${x#winlux_host_uuid=}" ;;
    winlux_loop=*)      LOOP_REL="$(printf '%s' "${x#winlux_loop=}" | sed 's/%20/ /g')" ;;
    winlux_root_fs=*)   ROOT_FS="${x#winlux_root_fs=}" ;;
  esac
done

[ -z "$HOST_UUID" ] && exit 0
[ -z "$LOOP_REL" ] && exit 0

for mod in ntfs3 nls_utf8 fuse exfat vfat loop nvme ahci vmd usb_storage uas virtio_pci virtio_blk virtio_scsi; do
  modprobe "$mod" 2>/dev/null || true
done

TARGET_NORM="$(printf '%s' "$HOST_UUID" | tr '[:upper:]' '[:lower:]' | tr -d '-')"
HOST_DEV=""
mkdir -p /winlux_host

i=0
while [ "$i" -lt 30 ]; do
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
  [ -n "$HOST_DEV" ] && break
  sleep 0.5
  i=$((i + 1))
done

# Fallback: probe all partitions for the loop file path
if [ -z "$HOST_DEV" ]; then
  for cand in $(blkid -o device 2>/dev/null); do
    if _winlux_mount_host "$cand" /winlux_host; then
      if [ -f "/winlux_host${LOOP_REL}" ]; then
        HOST_DEV="$cand"
        break
      fi
      umount /winlux_host 2>/dev/null || true
    fi
  done
fi

if [ -z "$HOST_DEV" ]; then
  panic "WinLux: host partition ${HOST_UUID} (and ${LOOP_REL}) not found!"
fi

if ! grep -q " /winlux_host " /proc/mounts 2>/dev/null; then
  _winlux_mount_host "$HOST_DEV" /winlux_host || panic "WinLux: refusing to force-mount ${HOST_DEV} (dirty or hibernated NTFS). Boot Windows, run 'powercfg /h off', and run 'chkdsk <drive>: /f'."
fi

IMG_PATH="/winlux_host${LOOP_REL}"
[ -f "$IMG_PATH" ] || panic "WinLux: loop image not found at ${IMG_PATH}"

LOOP_DEV="$(losetup -f --show "$IMG_PATH")"
[ -n "$LOOP_DEV" ] || panic "WinLux: failed to attach loop device"

echo "ROOT=${LOOP_DEV}" >> /conf/param.conf
echo "ROOTFSTYPE=${ROOT_FS}" >> /conf/param.conf

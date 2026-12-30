#!/bin/sh
PREREQ=""
prereqs() { echo "$PREREQ"; }
case "${1:-}" in
  prereqs) prereqs; exit 0 ;;
esac

. /scripts/functions

HOST_UUID=""
LOOP_REL=""
ROOT_FS="ext4"
for x in $(cat /proc/cmdline); do
  case "$x" in
    winlux_host_uuid=*) HOST_UUID="${x#winlux_host_uuid=}" ;;
    winlux_loop=*)      LOOP_REL="${x#winlux_loop=}" ;;
    winlux_root_fs=*)   ROOT_FS="${x#winlux_root_fs=}" ;;
  esac
done

[ -z "$HOST_UUID" ] && exit 0
[ -z "$LOOP_REL" ] && exit 0

modprobe ntfs3 2>/dev/null || true
modprobe loop 2>/dev/null || true

HOST_DEV=""
i=0
while [ "$i" -lt 30 ]; do
  HOST_DEV="$(blkid -U "$HOST_UUID" 2>/dev/null || true)"
  [ -z "$HOST_DEV" ] && HOST_DEV="$(blkid -t PARTUUID="$HOST_UUID" -o device 2>/dev/null | head -n1 || true)"
  [ -n "$HOST_DEV" ] && break
  sleep 0.5
  i=$((i + 1))
done

if [ -z "$HOST_DEV" ]; then
  panic "WinLux: host NTFS partition ${HOST_UUID} not found!"
fi

mkdir -p /winlux_host
if ! mount -t ntfs3 -o rw,noatime,iocharset=utf8 "$HOST_DEV" /winlux_host 2>/dev/null; then
  mount -t ntfs3 -o rw,force,noatime,iocharset=utf8 "$HOST_DEV" /winlux_host || panic "WinLux: failed to mount ${HOST_DEV}"
fi

IMG_PATH="/winlux_host${LOOP_REL}"
[ -f "$IMG_PATH" ] || panic "WinLux: loop image not found at ${IMG_PATH}"

LOOP_DEV="$(losetup -f --show "$IMG_PATH")"
[ -n "$LOOP_DEV" ] || panic "WinLux: failed to attach loop device"

echo "ROOT=${LOOP_DEV}" >> /conf/param.conf
echo "ROOTFSTYPE=${ROOT_FS}" >> /conf/param.conf

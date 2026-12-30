#!/bin/sh
type getarg >/dev/null 2>&1 || . /lib/dracut-lib.sh

HOST_UUID="$(getarg winlux_host_uuid=)"
LOOP_REL="$(getarg winlux_loop=)"
ROOT_FS="$(getarg winlux_root_fs=)"
[ -z "$ROOT_FS" ] && ROOT_FS="ext4"

[ -z "$HOST_UUID" ] && return 0
[ -z "$LOOP_REL" ] && return 0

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

[ -n "$HOST_DEV" ] || { warn "WinLux: host partition ${HOST_UUID} not found"; return 1; }

mkdir -p /winlux_host
if ! mount -t ntfs3 -o rw,noatime,iocharset=utf8 "$HOST_DEV" /winlux_host 2>/dev/null; then
    mount -t ntfs3 -o rw,force,noatime,iocharset=utf8 "$HOST_DEV" /winlux_host || return 1
fi

IMG_PATH="/winlux_host${LOOP_REL}"
[ -f "$IMG_PATH" ] || { warn "WinLux: missing loop image ${IMG_PATH}"; return 1; }

LOOP_DEV="$(losetup -f --show "$IMG_PATH")"
[ -n "$LOOP_DEV" ] || return 1

mount -t "$ROOT_FS" -o rw,noatime "$LOOP_DEV" "$NEWROOT" || return 1
mkdir -p "$NEWROOT/mnt/host"
mount --move /winlux_host "$NEWROOT/mnt/host" 2>/dev/null || true

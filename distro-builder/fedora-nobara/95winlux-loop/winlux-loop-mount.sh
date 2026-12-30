#!/bin/sh
type getarg >/dev/null 2>&1 || . /lib/dracut-lib.sh

[ -f /tmp/winlux-loop-attached ] && return 0

HOST_UUID="$(getarg winlux_host_uuid=)"
LOOP_REL="$(getarg winlux_loop= | sed 's/%20/ /g')"
[ -z "$HOST_UUID" ] && return 0
[ -z "$LOOP_REL" ] && return 0

_winlux_mount_host() {
    _dev="$1"
    _mnt="$2"
    mount -t ntfs3 -o rw,noatime,iocharset=utf8 "$_dev" "$_mnt" 2>/dev/null && return 0
    mount -t ntfs3 -o rw,force,noatime,iocharset=utf8 "$_dev" "$_mnt" 2>/dev/null && return 0
    mount -t exfat -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
    mount -t vfat  -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
    mount -o rw,noatime "$_dev" "$_mnt" 2>/dev/null && return 0
    return 1
}

for mod in ntfs3 exfat vfat loop nvme ahci vmd usb_storage uas; do
    modprobe "$mod" 2>/dev/null || true
done

TARGET_NORM="$(printf '%s' "$HOST_UUID" | tr '[:upper:]' '[:lower:]' | tr -d '-')"
HOST_DEV=""
mkdir -p /winlux_host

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

[ -n "$HOST_DEV" ] || return 0

if ! grep -q " /winlux_host " /proc/mounts 2>/dev/null; then
    _winlux_mount_host "$HOST_DEV" /winlux_host || return 0
fi

IMG_PATH="/winlux_host${LOOP_REL}"
[ -f "$IMG_PATH" ] || return 0

LOOP_DEV="$(losetup -f --show "$IMG_PATH")"
[ -n "$LOOP_DEV" ] || return 0

LOOP_UUID="$(blkid -s UUID -o value "$LOOP_DEV" 2>/dev/null || true)"
if [ -n "$LOOP_UUID" ]; then
    mkdir -p /dev/disk/by-uuid
    ln -sf "$LOOP_DEV" "/dev/disk/by-uuid/${LOOP_UUID}"
fi

: > /tmp/winlux-loop-attached
udevadm settle --timeout=5 2>/dev/null || true

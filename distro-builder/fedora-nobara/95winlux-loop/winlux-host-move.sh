#!/bin/sh
[ -d /winlux_host ] || return 0
grep -q " /winlux_host " /proc/mounts 2>/dev/null || return 0
mkdir -p "${NEWROOT}/mnt/host"
mount --move /winlux_host "${NEWROOT}/mnt/host" 2>/dev/null || true

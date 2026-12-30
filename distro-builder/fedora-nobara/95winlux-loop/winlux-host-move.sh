#!/bin/sh
[ -d /winlux_host ] || return 0
grep -q " /winlux_host " /proc/mounts 2>/dev/null || return 0
TARGET_ROOT="${NEWROOT:-/sysroot}"
mkdir -p "${TARGET_ROOT}/mnt/host"
mount --make-private / 2>/dev/null || true
mount --move /winlux_host "${TARGET_ROOT}/mnt/host" 2>/dev/null \
  || mount --rbind /winlux_host "${TARGET_ROOT}/mnt/host" 2>/dev/null \
  || true

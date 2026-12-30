#!/bin/sh
PREREQ=""
prereqs() { echo "$PREREQ"; }
case "${1:-}" in
  prereqs) prereqs; exit 0 ;;
esac

[ -d /winlux_host ] || exit 0
grep -q " /winlux_host " /proc/mounts 2>/dev/null || exit 0
mkdir -p "${rootmnt}/mnt/host"
mount --move /winlux_host "${rootmnt}/mnt/host" 2>/dev/null || true

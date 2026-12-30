#!/usr/bin/env bash
# Repairs WinLux installs where the user is "not in the sudoers file".
# Must run as root. If you have no root access, add init=/bin/bash to the end of
# the "linux" line in the GRUB menu (press e, then Ctrl+X) and run it from there.
#
# Usage: bash winlux-fix-sudo.sh [username]
set -euo pipefail
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

die() { echo "ERROR: $*" >&2; exit 1; }

[ "$(id -u)" -eq 0 ] || die "run this as root (see the notes at the top of this script)."

TARGET="${1:-}"
if [ -z "$TARGET" ]; then
  mapfile -t FOUND < <(awk -F: '$3>=1000 && $3<60000 && $6 ~ "^/home/" && $7 !~ /(nologin|false)$/ {print $1}' /etc/passwd)
  [ "${#FOUND[@]}" -gt 0 ] || die "no regular user found."
  [ "${#FOUND[@]}" -eq 1 ] || die "several users found (${FOUND[*]}). Run again with the username at the end."
  TARGET="${FOUND[0]}"
fi
id "$TARGET" >/dev/null 2>&1 || die "user '$TARGET' does not exist."
[ "$(id -u "$TARGET")" -ne 0 ] || die "'$TARGET' is root already."

if ! [ -w /etc/group ]; then
  mount -o remount,rw / || die "could not make / writable."
fi

in_group() { id -nG "$1" | tr ' ' '\n' | grep -qx "$2"; }

ADMIN=""
for g in wheel sudo; do
  if grep -q "^${g}:" /etc/group; then ADMIN="$g"; break; fi
done
[ -n "$ADMIN" ] || die "neither a wheel nor a sudo group exists."

echo "Fixing user '$TARGET' (admin group: $ADMIN)..."
usermod -aG "$ADMIN" "$TARGET"
for g in video audio input network lp plugdev storage render; do
  if grep -q "^${g}:" /etc/group; then usermod -aG "$g" "$TARGET"; fi
done

# The WinLux bug added the user to the root group instead of the ones above.
if in_group "$TARGET" root; then gpasswd -d "$TARGET" root >/dev/null; fi

RULES=/etc/sudoers.d/10-winlux
if ! grep -qsE "^%${ADMIN}[[:space:]]+ALL=" "$RULES"; then
  mkdir -p /etc/sudoers.d
  TMP="$(mktemp /etc/sudoers.d/.winlux.XXXXXX)"
  trap 'rm -f "$TMP"' EXIT
  printf '%%wheel ALL=(ALL:ALL) ALL\n%%sudo ALL=(ALL:ALL) ALL\n' > "$TMP"
  chmod 440 "$TMP"
  visudo -cf "$TMP" >/dev/null || die "generated sudo rule failed validation."
  mv -f "$TMP" "$RULES"
fi
grep -qE '^[@#]includedir[[:space:]]+/etc/sudoers.d' /etc/sudoers \
  || echo "WARNING: /etc/sudoers does not include /etc/sudoers.d, so the rule may be ignored."

# Leftovers from the CachyOS live session that give every wheel member root without a password.
if grep -qsE '^%wheel[[:space:]].*NOPASSWD:[[:space:]]*ALL' /etc/sudoers.d/g_wheel; then
  rm -f /etc/sudoers.d/g_wheel
fi
rm -f /etc/polkit-1/rules.d/49-nopasswd_global.rules
sync

in_group "$TARGET" "$ADMIN" || die "'$TARGET' is still not in $ADMIN."
echo "Done: $(id "$TARGET")"
if [ "$$" -eq 1 ] || [ "$PPID" -eq 1 ]; then
  echo "Now type:  exec /sbin/init"
else
  echo "Log out and back in, then check with:  sudo whoami"
fi

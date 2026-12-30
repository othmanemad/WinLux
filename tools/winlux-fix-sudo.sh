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
# Leftovers from the CachyOS live session that give every wheel member root without a password.
# Remove them before adding the user to wheel, so a failure below cannot leave them active.
if grep -qsE '^%wheel[[:space:]].*NOPASSWD:[[:space:]]*ALL' /etc/sudoers.d/g_wheel; then
  rm -f /etc/sudoers.d/g_wheel
fi
rm -f /etc/polkit-1/rules.d/49-nopasswd_global.rules
rm -f /etc/ssh/sshd_config.d/10-archiso.conf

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

in_group "$TARGET" "$ADMIN" || die "'$TARGET' is still not in $ADMIN."

# The CachyOS live ISO leaves root with an empty password. Lock it last, and only once the user
# has a password and sudo accepts them, so this never removes the only way to become root.
if grep -q '^root::' /etc/shadow; then
  if passwd -S "$TARGET" | grep -qE "^$TARGET PS? " \
    && LC_ALL=C sudo -l -U "$TARGET" | grep -qE '^[[:space:]]+\(ALL( : ALL)?\) ALL$'; then
    passwd -l root >/dev/null
    echo "Locked the root account, which had an empty password."
  else
    echo "WARNING: root has an empty password. Not locking it, because '$TARGET' cannot use sudo yet."
  fi
fi
sync

echo "Done: $(id "$TARGET")"
echo "sudo now asks for the password of '$TARGET'."
echo "If you kept the default WinLux password (winlux), change it now:  passwd $TARGET"
if [ -e /etc/systemd/system/multi-user.target.wants/sshd.service ]; then
  echo "SSH login is on. If you do not use it, turn it off:  sudo systemctl disable --now sshd"
fi
if [ "$$" -eq 1 ] || [ "$PPID" -eq 1 ]; then
  echo "Now type:  exec /sbin/init"
else
  echo "Log out and back in, then check with:  sudo whoami"
fi

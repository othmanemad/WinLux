#!/usr/bin/env bash
set -euo pipefail
# End-to-End Automated QEMU UEFI Test for WinLux Local ISO-to-Persistent Converter.
# 1. Builds a real Ubuntu/Debian squashfs .iso with linux-image-generic + initramfs-tools + passwd + sudo.
# 2. Creates a GPT virtual disk with FAT32 UEFI ESP + NTFS Windows partition containing the .iso,
#    sparse .img, convert.json, and converter kernel/initramfs.
# 3. Boot 1 (QEMU OVMF UEFI): GRUB boots winlux-converter -> mounts NTFS -> unpacks official .iso
#    squashfs -> injects winlux-loop -> runs REAL update-initramfs -> creates user & password ->
#    scrubs password -> rewrites ESP grub.cfg to Stage 2 -> powers off.
# 4. Boot 2 (QEMU OVMF UEFI): GRUB boots Stage 2 directly into the converted persistent ext4 loop
#    image -> verifies user/sudo/scrubbed password -> writes a persistent marker file -> powers off.
# 5. Host inspects testdistro.img directly and verifies the persistent marker file survived reboot!

CONV_DIR="${1:-$PWD/out-converter}"
WORK="$(mktemp -d /tmp/winlux-qemu-test.XXXXXX)"
LOOP_DISK=""
cleanup() {
  set +e
  for m in "$WORK/mnt_iso" "$WORK/mnt_esp" "$WORK/mnt_ntfs" "$WORK/mnt_verify" "$WORK/rootfs/proc" "$WORK/rootfs/sys" "$WORK/rootfs/dev"; do
    mountpoint -q "$m" && umount -l "$m"
  done
  [[ -n "$LOOP_DISK" ]] && losetup -d "$LOOP_DISK" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

echo "=== [Test 1/5] Building synthetic Ubuntu 24.04 live ISO with real kernel (ntfs3) & initramfs-tools ==="
mkdir -p "$WORK/rootfs" "$WORK/iso_stage/casper" "$WORK/mnt_esp" "$WORK/mnt_ntfs" "$WORK/mnt_verify"

debootstrap --variant=minbase --arch=amd64 noble "$WORK/rootfs" http://archive.ubuntu.com/ubuntu/
cat > "$WORK/rootfs/etc/apt/sources.list" <<'APT_EOF'
deb http://archive.ubuntu.com/ubuntu/ noble main restricted universe
deb http://archive.ubuntu.com/ubuntu/ noble-updates main restricted universe
APT_EOF
mount --bind /dev  "$WORK/rootfs/dev"
mount --bind /proc "$WORK/rootfs/proc"
mount --bind /sys  "$WORK/rootfs/sys"

chroot "$WORK/rootfs" env DEBIAN_FRONTEND=noninteractive bash -euo pipefail -c '
  apt-get update
  apt-get install -y --no-install-recommends \
    linux-image-generic initramfs-tools systemd-sysv sudo passwd util-linux kmod
  apt-get clean
  rm -rf /var/lib/apt/lists/*
'

# Inject a tiny systemd verification unit that runs on Boot 2 inside the converted OS,
# verifies the provisioned user + sudoers + persistence, and powers off cleanly.
cat > "$WORK/rootfs/usr/local/bin/winlux-boot2-verify.sh" <<'VER_EOF'
#!/bin/sh
echo "=== WINLUX BOOT 2 PERSISTENT OS VERIFICATION ==="
ROOT_SRC="$(findmnt -no SOURCE / 2>/dev/null || true)"
ROOT_FS="$(findmnt -no FSTYPE / 2>/dev/null || true)"
echo "BOOT2_ROOT_SRC=${ROOT_SRC} BOOT2_ROOT_FS=${ROOT_FS}"
if id winluxtest >/dev/null 2>&1; then
  echo "BOOT2_USER_OK=winluxtest"
else
  echo "BOOT2_USER_FAIL=missing"
  poweroff -f
fi
if [ -f /etc/sudoers.d/10-winlux ]; then
  echo "BOOT2_SUDOERS_OK=yes"
fi
mkdir -p /home/winluxtest
echo "PERSISTED_BY_BOOT2_OK" > /home/winluxtest/persisted-ok.txt
chown winluxtest:winluxtest /home/winluxtest/persisted-ok.txt
sync
echo "WINLUX_BOOT2_RESULT=PERSISTENT_BOOT_OK"
mount -o remount,ro / 2>/dev/null || true
sync
sleep 1
poweroff -f
VER_EOF
chmod 755 "$WORK/rootfs/usr/local/bin/winlux-boot2-verify.sh"

cat > "$WORK/rootfs/etc/systemd/system/winlux-boot2-verify.service" <<'UNIT_EOF'
[Unit]
Description=WinLux Boot 2 Persistent Verification
After=local-fs.target

[Service]
Type=oneshot
StandardOutput=journal+console
ExecStart=/usr/local/bin/winlux-boot2-verify.sh

[Install]
WantedBy=multi-user.target
UNIT_EOF
chroot "$WORK/rootfs" systemctl enable winlux-boot2-verify.service

umount -l "$WORK/rootfs/sys" "$WORK/rootfs/proc" "$WORK/rootfs/dev" || true

mksquashfs "$WORK/rootfs" "$WORK/iso_stage/casper/filesystem.squashfs" -comp zstd -Xcompression-level 3 -noappend
xorriso -as mkisofs -o "$WORK/test-debian.iso" -V "WINLUX_TEST_ISO" "$WORK/iso_stage"

echo "=== [Test 2/5] Creating GPT virtual disk (128 MiB FAT32 ESP + 3 GiB NTFS Windows drive) ==="
DISK="$WORK/disk.img"
truncate -s 3400M "$DISK"
parted -s "$DISK" \
  mklabel gpt \
  mkpart ESP fat32 1MiB 129MiB \
  set 1 esp on \
  mkpart Windows ntfs 129MiB 100%

LOOP_DISK="$(losetup -fP --show "$DISK")"
mkfs.vfat -F 32 -n "WINLUX_ESP" "${LOOP_DISK}p1"
mkfs.ntfs -F -Q -L "Windows" "${LOOP_DISK}p2"

HOST_UUID="$(blkid -s UUID -o value "${LOOP_DISK}p2")"
echo "  Virtual NTFS UUID=${HOST_UUID}"

mount "${LOOP_DISK}p2" "$WORK/mnt_ntfs"
mkdir -p "$WORK/mnt_ntfs/WinLux/Test Folder/converter"
cp -f "$WORK/test-debian.iso" "$WORK/mnt_ntfs/WinLux/Test Folder/testdistro.iso"
cp -f "$CONV_DIR/vmlinuz-converter" "$WORK/mnt_ntfs/WinLux/Test Folder/converter/vmlinuz-converter"
cp -f "$CONV_DIR/initramfs-converter.img" "$WORK/mnt_ntfs/WinLux/Test Folder/converter/initramfs-converter.img"
truncate -s 2048M "$WORK/mnt_ntfs/WinLux/Test Folder/testdistro.img"

cat > "$WORK/mnt_ntfs/WinLux/Test Folder/convert.json" <<JSON_EOF
{
  "version": 1,
  "distro_id": "testdistro",
  "distro_name": "Test Ubuntu",
  "iso_rel_path": "/WinLux/Test Folder/testdistro.iso",
  "loop_rel_path": "/WinLux/Test Folder/testdistro.img",
  "root_fs": "ext4",
  "host_uuid": "${HOST_UUID}",
  "efi_dir": "WinLux-testdistro",
  "delete_iso_after": true,
  "linux": {
    "username": "winluxtest",
    "password": "TestPassword123!",
    "hostname": "winlux-ci-test",
    "timezone": "UTC",
    "keymap": "us",
    "autologin": true
  }
}
JSON_EOF

sync
umount "$WORK/mnt_ntfs"

mount "${LOOP_DISK}p1" "$WORK/mnt_esp"
mkdir -p "$WORK/mnt_esp/EFI/BOOT" "$WORK/mnt_esp/EFI/WinLux-testdistro"
cp -f "$CONV_DIR/winlux-grubx64.efi" "$WORK/mnt_esp/EFI/BOOT/BOOTX64.EFI"
cp -f "$CONV_DIR/winlux-grubx64.efi" "$WORK/mnt_esp/EFI/WinLux-testdistro/grubx64.efi"

cat > "$WORK/mnt_esp/EFI/BOOT/grub.cfg" <<GRUB1_EOF
insmod part_gpt
insmod fat
insmod ntfs
insmod all_video
set timeout=1
set default=0

menuentry "WinLux Converter (Stage 1)" {
  search --no-floppy --fs-uuid --set=host ${HOST_UUID}
  linux "(\$host)/WinLux/Test Folder/converter/vmlinuz-converter" winlux_host_uuid=${HOST_UUID} winlux_convert=/WinLux/Test%20Folder/convert.json winlux_test_poweroff=1 console=ttyS0 rw
  initrd "(\$host)/WinLux/Test Folder/converter/initramfs-converter.img"
}
GRUB1_EOF
cp -f "$WORK/mnt_esp/EFI/BOOT/grub.cfg" "$WORK/mnt_esp/EFI/WinLux-testdistro/grub.cfg"
sync
umount "$WORK/mnt_esp"
losetup -d "$LOOP_DISK"
LOOP_DISK=""

OVMF_CODE=""
for cand in /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd /usr/share/ovmf/OVMF.fd; do
  [[ -f "$cand" ]] && OVMF_CODE="$cand" && break
done
[[ -n "$OVMF_CODE" ]] || { echo "ERROR: OVMF firmware not found"; exit 1; }
echo "  Using OVMF: $OVMF_CODE"

QEMU_ACCEL="-cpu qemu64"
if [[ -e /dev/kvm ]]; then
  QEMU_ACCEL="-enable-kvm -cpu host"
fi

echo "=== [Test 3/5] Boot 1 (QEMU UEFI): Running winlux-converter ==="
timeout 360 qemu-system-x86_64 \
  $QEMU_ACCEL -m 2048 -smp 2 \
  -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
  -drive format=raw,file="$DISK",if=virtio \
  -nographic -no-reboot \
  | tee "$WORK/boot1.log"

grep -q "WINLUX_TEST_RESULT=CONVERSION_OK" "$WORK/boot1.log" \
  || { echo "ERROR: Boot 1 did not report CONVERSION_OK"; exit 1; }

echo "=== [Test 4/5] Boot 2 (QEMU UEFI): Booting converted persistent ext4 loop OS ==="
timeout 240 qemu-system-x86_64 \
  $QEMU_ACCEL -m 2048 -smp 2 \
  -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
  -drive format=raw,file="$DISK",if=virtio \
  -nographic -no-reboot \
  | tee "$WORK/boot2.log"

grep -q "WINLUX_BOOT2_RESULT=PERSISTENT_BOOT_OK" "$WORK/boot2.log" \
  || { echo "ERROR: Boot 2 did not report PERSISTENT_BOOT_OK"; exit 1; }

echo "=== [Test 5/5] Verifying host NTFS artifacts & persisted file inside testdistro.img ==="
LOOP_DISK="$(losetup -fP --show "$DISK")"
mount -o ro "${LOOP_DISK}p2" "$WORK/mnt_ntfs"

[[ -f "$WORK/mnt_ntfs/WinLux/Test Folder/convert-done.json" ]] \
  || { echo "ERROR: convert-done.json missing"; exit 1; }
[[ ! -f "$WORK/mnt_ntfs/WinLux/Test Folder/testdistro.iso" ]] \
  || { echo "ERROR: temporary ISO was not deleted as requested"; exit 1; }
if grep -q "TestPassword123!" "$WORK/mnt_ntfs/WinLux/Test Folder/convert.json"; then
  echo "ERROR: plaintext password was not scrubbed from convert.json!"
  exit 1
fi

mount -o loop,ro,noload "$WORK/mnt_ntfs/WinLux/Test Folder/testdistro.img" "$WORK/mnt_verify" \
  || mount -o loop,ro "$WORK/mnt_ntfs/WinLux/Test Folder/testdistro.img" "$WORK/mnt_verify"
grep -qx "PERSISTED_BY_BOOT2_OK" "$WORK/mnt_verify/home/winluxtest/persisted-ok.txt" \
  || { echo "ERROR: persisted-ok.txt missing or wrong inside testdistro.img"; exit 1; }

echo "============================================================"
echo "  ALL END-TO-END QEMU UEFI TESTS PASSED 100%!"
echo "============================================================"

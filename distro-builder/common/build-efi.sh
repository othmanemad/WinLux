#!/usr/bin/env bash
set -euo pipefail
# Builds a standalone GRUB UEFI loader (winlux-grubx64.efi) capable of booting
# Linux loop images from NTFS, ext4, or btrfs partitions.

OUT_DIR="${1:-.}"
mkdir -p "$OUT_DIR"

TMP_CFG="$(mktemp)"
trap 'rm -f "$TMP_CFG"' EXIT

cat > "$TMP_CFG" <<'EOF'
configfile ($cmdpath)/grub.cfg
EOF

GRUB_MK="$(command -v grub-mkstandalone || command -v grub2-mkstandalone || true)"
if [[ -z "$GRUB_MK" ]]; then
  echo "ERROR: Neither grub-mkstandalone nor grub2-mkstandalone found." >&2
  exit 127
fi

"$GRUB_MK" \
  --format=x86_64-efi \
  --output="$OUT_DIR/winlux-grubx64.efi" \
  --modules="part_gpt part_msdos fat ntfs ntfscomp ext2 btrfs iso9660 loopback search search_fs_uuid search_fs_file search_label probe linux normal configfile efi_gop all_video echo test" \
  "boot/grub/grub.cfg=$TMP_CFG"

echo "Built standalone GRUB EFI loader: $OUT_DIR/winlux-grubx64.efi"

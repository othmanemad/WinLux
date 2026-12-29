# CONTEXT.md — WinLux Project Context & Handoff

## 1. Overview & Goal
**WinLux** is a universal, open-source **Linux-on-Windows Installer & Multi-Distro Desktop Launcher** ("Wubi 2.0" for UEFI).

- **Install model:** Standard **Linux `.iso` image** (GRUB loopback, most common), persistent Wubi-style loop image inside any Windows/secondary/USB drive (`<Drive>:\WinLux\<id>\<id>.img`, zero repartitioning), **or** full **Dedicated Whole-Drive** GPT install onto any non-Windows physical disk (both `.iso` and `.img.zst` bundles, with strict OS-disk lockouts and explicit `ERASE DISK N` confirmation).
- **Desktop integration:** Each installed distro gets its own Windows Desktop icon shortcut (`Launch <Distro Name>.lnk` with `<id>.ico`). Double-clicking schedules a one-shot UEFI reboot directly into that distro (`bcdedit /set {fwbootmgr} bootsequence {GUID}`). Normal reboots always return straight to Windows.
- **Distro strategy:** Built-in distro catalog (`catalog/distros.json`) + **`.iso` image boot** (v0.2.0) + local `.img.zst` bundle import + open-source reproducible builder scripts (`distro-builder/`).
- **Origin:** Generalized from the proven Wubi-style UEFI loop-boot architecture developed for PengVIn OS, kept 100% standalone and distro-agnostic.

---

## 2. Repository Structure

| Path | Purpose |
| :--- | :--- |
| `AGENTS.md` | Non-negotiable safety rules, multi-distro invariants, build & test commands |
| `CONTEXT.md` | Project overview, architecture, verified state, and roadmap (this file) |
| `README.md` | GitHub-facing documentation and quickstart |
| `LICENSE` | MIT License |
| `.gitignore` | Excludes `target/`, `*.img`, `*.img.zst`, `*.iso`, `*.efi`, `*.key`, `dist/`, `out/` |
| `catalog/distros.json` | 7 catalog entries: `cachyos`, `ubuntu`, `fedora`, `arch`, `debian`, `mint`, `custom` |
| `assets/icons/` | Generated 128×128 RGBA `.png` + multi-size Windows `.ico` icons (8 emblems incl. `winlux`) |
| `distro-builder/common/` | Generalized `winlux-loop.{install,hook}`, `winlux-firstboot.{py,service}`, `build-efi.sh` |
| `distro-builder/arch-cachyos/` | Reproducible `build-distro.sh` + `packages-minimal.txt` for Arch & CachyOS |
| `winlux-launcher/` | Native Rust (`eframe`/`egui` 0.31) GUI installer & multi-distro dashboard (`bin: WinLux`, `v0.5.0`) |

### `winlux-launcher/src/` Modules
- **`main.rs`**: Deep Slate UI (`980×660`), sidebar with `v0.2.0` pill + installed count + System Health card, empty-state "How It Works" strip, inline Reboot/Uninstall confirmations, left-to-right 3-step install wizard (`Distro & Source` → `Storage & Options` → `Review & Install`), ISO & Bundle source switcher, family filter pills, free-space bars, color-coded toast banner, pre-flight checklist, dry-run JSON exporter, live progress bar + log console, and one-click Fast Startup toggle.
- **`catalog.rs`**: Loads `catalog/distros.json` (with embedded `include_str!` fallback) and embedded PNG/ICO icon bytes.
- **`model.rs`**: `InstallMode`, `InstallSourceKind` (`Iso` / `Bundle`, backwards-compatible serde default `Bundle`), `IsoBootPreset` (`Auto`, `LoopbackCfg`, `UbuntuCasper`, `ArchIso`, `FedoraDracut`, `DebianLive`), `IsoProbeInfo`, `WinLuxInstallConfig`, `BundleManifest`, `InstalledDistro`, `WinLuxState`, `generate_grub_cfg()`, `generate_iso_grub_cfg()`, and 9 unit tests.
- **`sysprobe.rs`**: Real Windows volume probing including **16-hex NTFS Volume Serial UUID** (`fsutil fsinfo ntfsinfo`), `probe_iso_file()` (`Mount-DiskImage` inspection with guaranteed `Dismount-DiskImage`), `find_bundled_grub_efi()`, `probe_bundle_dir()`, `disable_fast_startup()`, and `scan_installed_distros()`.
- **`deploy.rs`**: `deploy_iso_distro()` (copy with progress or in-place, standalone GRUB EFI or ISO-extracted fallback, ESP + BCD `/addlast`, Desktop `.lnk`), `deploy_distro()` (`.img.zst` loop extraction), `launch_distro()`, `repair_desktop_shortcut()`, and `uninstall_distro()`.

---

## 3. Target On-Disk Layouts (Windows)

```text
<Drive>:\WinLux\<distro-id>\
├── <distro-id>.iso (or .img)  # Bootable ISO image or persistent ext4/btrfs root filesystem
├── <distro-id>.ico            # Distro icon for Windows Desktop shortcut
├── install.json               # Provisioning / ISO config
├── winlux-meta.json           # Dashboard metadata (scanned by WinLux)
├── boot-guid.txt              # Registered UEFI firmware boot entry GUID
├── grub.cfg                   # Backup copy of generated GRUB config
└── Launch <Distro Name>.cmd   # One-shot reboot script (safe WINLUX_SELF elevation)

<ESP>:\EFI\WinLux-<distro-id>\
├── grubx64.efi                # Standalone GRUB UEFI loader (or shimx64.efi + mmx64.efi + signed payload)
└── grub.cfg                   # UUID-anchored ISO loopback or persistent loop boot entry
```

### Supported Sources
1. **Standard `.iso` Image:** Any official UEFI Linux ISO (`loopback.cfg`, Casper, `archiso`, Dracut Live, Debian Live). Optionally supply a standalone NTFS-capable `winlux-grubx64.efi` if the ISO's built-in EFI loader lacks NTFS/loopback modules.
2. **Universal `.img.zst` Bundle:** Required: `rootfs.img.zst`, `winlux-manifest.json`, `winlux-grubx64.efi`. Optional: `<distro-id>.ico`, and Secure Boot payload (`shimx64.efi`, `mmx64.efi`, `winlux-mok.cer`, `vmlinuz`, `initramfs.img`).

---

## 4. Current Verified State (`v0.5.0`)
- **Version:** `0.5.0` (`winlux-launcher/Cargo.toml`)
- **UI overhaul:** Pure AMOLED true-black (`#000000`) theme, custom vector-painted dots/connector lines/accent bars (zero missing Unicode glyph boxes), real WinLux titlebar/taskbar icon, responsive `ui.columns(2)` distro grid & full-width segmented source tabs (zero right-edge clipping), fixed top-down System Health sidebar card, and 3-zone wizard layout (fixed header + scrollable body + fixed bottom action bar).
- **Unit tests:** `cargo test` in `winlux-launcher/` (13 tests).
- **Windows release build:** Native MSVC build `winlux-launcher/target/release/WinLux.exe` (with embedded `winlux.ico` + `requireAdministrator` manifest).
- **Release packaging:** `WinLux.exe`, `WinLux-v0.5.0-win64.zip`, `SHA256SUMS.txt`.

---

## 5. Planned Next Steps
1. **Test `WinLux.exe` v0.2.0 end-to-end on real Windows** with Ubuntu, Arch/CachyOS, and Fedora ISOs (copy & in-place modes, Desktop `.lnk` icon, one-shot reboot, uninstall).
2. **Optional:** Bundle a prebuilt NTFS-capable standalone `winlux-grubx64.efi` beside `WinLux.exe` so stock ISOs whose built-in EFI loader lacks NTFS modules boot out of the box.
3. **Expand `distro-builder/`** with `debian-ubuntu/` (debootstrap) and `fedora/` (`dnf --installroot`) templates.
4. **Optional:** Implement dedicated-drive partitioning/formatting in `deploy.rs` and online release bundle downloads with SHA-256 verification.

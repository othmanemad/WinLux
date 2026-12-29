# CONTEXT.md — WinLux Project Context & Handoff

## 1. Overview & Goal
**WinLux** is a universal, open-source **Linux-on-Windows Installer & Multi-Distro Desktop Launcher** ("Wubi 2.0" for UEFI + Secure Boot).

- **Install model:** Resizable Wubi-style loop image inside Windows NTFS (`<Drive>:\WinLux\<id>\<id>.img`, zero repartitioning) **or** dedicated non-Windows drive.
- **Desktop integration:** Each installed distro gets its own Windows Desktop icon shortcut (`Launch <Distro Name>.lnk` with `<id>.ico`). Double-clicking schedules a one-shot UEFI reboot directly into that distro (`bcdedit /set {fwbootmgr} bootsequence {GUID}`). Normal reboots always return straight to Windows.
- **Distro strategy (v1):** Built-in distro catalog (`catalog/distros.json`) + local `.img.zst` bundle import + open-source reproducible builder scripts (`distro-builder/`).
- **Origin:** Generalized from the proven Wubi-style UEFI loop-boot architecture developed for PengVIn OS, kept 100% standalone and distro-agnostic.

---

## 2. Repository Structure

Root: `/home/govind/.gemini/antigravity/scratch/winlux` (`git init -b main`, MIT license, ready for GitHub)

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
| `winlux-launcher/` | Native Rust (`eframe`/`egui` 0.31) GUI installer & multi-distro dashboard (`bin: WinLux`) |

### `winlux-launcher/src/` Modules
- **`main.rs`**: Dark UI with sidebar navigation (`Installed Distros`, `Install Distro`, `Settings & Tools`), embedded distro icon textures, 3-step install wizard, dry-run JSON exporter, live progress bar + log viewer.
- **`catalog.rs`**: Loads `catalog/distros.json` (with embedded `include_str!` fallback) and embedded PNG/ICO icon bytes.
- **`model.rs`**: `InstallMode`, `WinLuxInstallConfig`, `BundleManifest`, `InstalledDistro`, `WinLuxState`, `sanitize_id()`, `validate()`, `generate_grub_cfg()`, and 5 unit tests.
- **`sysprobe.rs`**: Cross-platform volume/disk probe (real PowerShell/WMI on Windows; preview mock on Linux), `probe_bundle_dir()`, and `scan_installed_distros()` (supports `WINLUX_PREVIEW_ROOT` on Linux for testing dashboard cards).
- **`deploy.rs`**: Extracts `.img.zst` with progress updates, writes `install.json` + `winlux-meta.json` + `<id>.ico`, registers `\EFI\WinLux-<id>\` + BCD entry (`/addlast`), generates safe `WINLUX_SELF` `.cmd` launcher, creates OneDrive-safe Desktop `.lnk`, plus `launch_distro()`, `repair_desktop_shortcut()`, and `uninstall_distro()`.

---

## 3. Target On-Disk Layouts (Windows)

```text
<Drive>:\WinLux\<distro-id>\
├── <distro-id>.img            # Persistent ext4/btrfs root filesystem
├── <distro-id>.ico            # Distro icon for Windows Desktop shortcut
├── install.json               # First-boot provisioning config
├── winlux-meta.json           # Dashboard metadata (scanned by WinLux)
├── boot-guid.txt              # Registered UEFI firmware boot entry GUID
├── grub.cfg                   # Backup copy of generated GRUB config
└── Launch <Distro Name>.cmd   # One-shot reboot script (safe WINLUX_SELF elevation)

<ESP>:\EFI\WinLux-<distro-id>\
├── grubx64.efi                # Standalone GRUB UEFI loader (or shimx64.efi + mmx64.efi + signed payload)
└── grub.cfg                   # UUID-anchored loop/dedicated-drive boot entry
```

### Universal Bundle Format (for Importing into WinLux)
Required: `rootfs.img.zst`, `winlux-manifest.json`, `winlux-grubx64.efi`.
Optional: `<distro-id>.ico`, and Secure Boot payload (`shimx64.efi`, `mmx64.efi`, `winlux-mok.cer`, `vmlinuz`, `initramfs.img`).

---

## 4. Current Verified State
- **Builder & catalog validation:** `bash -n`, `py_compile`, and `jq .` all pass.
- **Unit tests:** `cargo test` → **5 passed, 0 failed** (zero compiler warnings).
- **Linux release build:** `winlux-launcher/target/release/WinLux` built cleanly (zero warnings).
- **Windows release build:** Cross-compiled `WinLux.exe` (`x86_64-pc-windows-msvc` via `cargo-xwin`, embedded `requireAdministrator` UAC + GUI subsystem + icon resource via `windres`) and copied to `~/Downloads/WinLux.exe`.
- **GUI smoke test:** `timeout 3 ./target/release/WinLux` on Wayland → **exit code 124** (rendered cleanly, zero panics/errors).
- **Git:** `git init -b main`, remote `origin` set to `https://github.com/pittyright-sudo/WinLux.git`.

---

## 5. Planned Next Steps
1. **Test `WinLux.exe` end-to-end on real Windows** (install, Desktop `.lnk` icon, one-shot reboot, uninstall).
2. **Expand `distro-builder/`** with `debian-ubuntu/` (debootstrap) and `fedora/` (`dnf --installroot`) templates + real distro SVG→ICO branding assets.
3. **Optional:** Implement dedicated-drive partitioning/formatting in `deploy.rs` and online release bundle downloads with SHA-256 verification.

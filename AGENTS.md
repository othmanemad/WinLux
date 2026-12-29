# AGENTS.md — Operational Rules & Invariants for WinLux

Read `CONTEXT.md` first for architecture, directory layout, and current state. Follow every rule below when modifying this repository.

---

## 1. Non-Negotiable Safety Rules
- **Never change Windows' default boot order.** Every installed distro must register via `bcdedit /set {fwbootmgr} displayorder {guid} /addlast` and launch via one-shot `bcdedit /set {fwbootmgr} bootsequence {guid}`. Normal reboots must always return straight to Windows.
- **Never modify the user's host Linux OS, existing PengVIn OS files (`C:\PengVInOS\`, `pengvin-os-prototype`), or live EFI partitions** unless explicitly asked.
- **Keep OS/boot disks locked** for dedicated-drive installation and require explicit destructive confirmation before any wipe operation.
- **Never commit large images or private keys** (`*.img`, `*.img.zst`, `*.iso`, `*.efi`, `*.key`, `*.pem`, `dist/`, `out/`). Keep `.gitignore` accurate before staging commits.
- **Never weaken the Windows UAC manifest.** `winlux-launcher/build.rs` embeds `requireAdministrator` because ESP mounting (`mountvol`) and `bcdedit` require elevation.

---

## 2. Multi-Distro Isolation & Desktop Icon Invariants
- Keep every distro **completely isolated** on disk:
  - Windows directory: `<Drive>:\WinLux\<distro-id>\` (`<distro-id>.img`, `<distro-id>.ico`, `install.json`, `winlux-meta.json`, `boot-guid.txt`, `Launch <Distro Name>.cmd`).
  - EFI directory: `\EFI\WinLux-<distro-id>\` (never share or overwrite another distro's `grubx64.efi`, `grub.cfg`, `vmlinuz`, or `initramfs.img`).
  - BCD description: `WinLux - <Distro Name>`.
  - Desktop shortcut: `Launch <Distro Name>.lnk` resolved via `[Environment]::GetFolderPath('Desktop')` (OneDrive-safe), pointing to `Launch <Distro Name>.cmd` with `<distro-id>.ico,0`.
- Keep `winlux` **100% distro-agnostic** — no hardcoded PengVIn-specific paths or settings in `winlux-launcher/` or `distro-builder/common/`.

---

## 3. File Hygiene, Linux Builder & Secure Boot Rules
- **Strict Unix LF (`\n`)** for all scripts and configs under `distro-builder/` (`.sh`, `.py`, `.hook`, `.install`, `.service`, `.txt`, `.json`). Zero `\r` bytes.
- **NTFS dirty-bit resilience:** Keep the `ntfs3` clean-mount → `force` retry fallback in `distro-builder/common/winlux-loop.hook`.
- **Secure Boot 200 MiB ESP budget:** Keep `kms`/`amdgpu`/`nvidia` **out** of ESP-loaded signed initramfs images (stay `< 100 MiB` so Windows' 200 MiB EFI partition never fills up).
- **Safe `.cmd` self-elevation:** Preserve `set "WINLUX_SELF=%~f0"` + `Start-Process -FilePath $env:WINLUX_SELF -Verb RunAs` in `build_launch_cmd_script()` so paths with spaces, parentheses, or apostrophes never break.
- **Icon fallback:** Always keep `assets/icons/*.png` and `*.ico` embedded in `winlux-launcher/src/catalog.rs` so the launcher binary works standalone even without external asset folders.

---

## 4. Common Workflows & Verification

- **Run unit tests (native Linux):**
  ```bash
  cd winlux-launcher
  cargo test
  ```
- **Build native release binary:**
  ```bash
  cd winlux-launcher
  cargo build --release
  ```
- **Smoke-test GUI on Wayland/X11:**
  ```bash
  timeout 3 ./winlux-launcher/target/release/WinLux
  # Exit code 124 = rendered and stayed alive cleanly
  ```
- **Cross-compile Windows `.exe`:**
  ```bash
  cd winlux-launcher
  cargo build --release --target x86_64-pc-windows-msvc
  # (or on Linux: cargo-xwin build --release --target x86_64-pc-windows-msvc)
  ```
- **Validate builder scripts & catalog:**
  ```bash
  bash -n distro-builder/common/winlux-loop.install distro-builder/common/winlux-loop.hook \
          distro-builder/common/build-efi.sh distro-builder/arch-cachyos/build-distro.sh
  python3 -m py_compile distro-builder/common/winlux-firstboot.py
  jq . catalog/distros.json >/dev/null
  ```
- **Before finishing any change:** verify `cargo test` passes, `git status` shows no stray binary images/secrets, and update `CONTEXT.md` if architecture, layout, or milestones changed.

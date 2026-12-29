# WinLux

**Universal Linux-on-Windows Installer & Launcher ("Wubi 2.0" for UEFI)**

WinLux lets you boot and install Linux distributions directly from a Windows PC — using either a **standard Linux `.iso` image** (most common) or a persistent **Wubi-style `.img.zst` loop bundle** (`C:\WinLux\<distro>\<distro>.img`, zero repartitioning required) — and automatically adds each distro's **own icon to your Windows Desktop**.

Double-click a distro's Desktop icon to perform a one-shot UEFI reboot directly into Linux (`bcdedit /set {fwbootmgr} bootsequence {GUID}`). Windows always stays your default OS, so a normal reboot returns straight to Windows.

---

## Features

- **Standard `.iso` Image Support (v0.2.0+):** Pick any official Linux `.iso` (Ubuntu, Linux Mint, Fedora, Arch Linux, CachyOS, Debian, or custom). WinLux inspects the ISO on Windows, detects the volume label and boot preset (`loopback.cfg`, Casper, `archiso`, Dracut Live, Debian Live), generates a UUID-anchored GRUB loopback config, and optionally copies the ISO into `WinLux\<id>\` for safekeeping.
- **Non-Windows Drive Installs (v0.3.0):** Install **Loop / ISO images** onto any secondary internal or removable **USB** volume without erasing data, **or** perform a full **Dedicated Whole-Drive** GPT install (512 MiB FAT32 standalone EFI + NTFS ISO data or raw Linux root partition) onto any non-Windows physical disk with OS-disk lockouts and explicit `ERASE DISK N` confirmation.
- **Persistent Loop Mode (`.img.zst` Bundles):** Extracts a persistent ext4/btrfs root image onto Windows or secondary drives with full first-boot user/hostname provisioning.
- **Modernized Dark Slate GUI:** Left-to-right 3-step install wizard, family filter pills, disk free-space bars, color-coded toast notifications, pre-flight checklist, inline **Confirm Reboot?** / **Confirm Delete?** protections, and real NTFS volume UUID detection (`fsutil fsinfo ntfsinfo`).
- **Post-Install Script Support (v0.4.0):** Attach any supported script (`.sh`, `.bash`, `.py`, `.pl`, `.zsh`) during Step 2 to automate software/driver installs or tweaks. WinLux automatically converts Windows CRLF endings to Unix LF, stages it in `post-install\`, and wires first-boot execution (user terminal autostart or root systemd service + Desktop re-run shortcut) for `.img.zst` bundles.
- **Multi-Distro Desktop Icons:** Every installed distro gets its own `.ico` Windows Desktop shortcut (`Launch CachyOS`, `Launch Ubuntu`, `Launch Fedora`, etc.).
- **Clean Uninstall:** Removes the distro's BCD entry, `\EFI\WinLux-<id>\` folder, Desktop shortcut, and `WinLux\<id>\` metadata directory cleanly.

---

## Layout

```text
winlux/
├── assets/icons/              # Multi-size Windows .ico + .png icons per distro
├── catalog/distros.json       # Built-in distro catalog metadata
├── distro-builder/
│   ├── common/                # Generalized winlux-loop initramfs hook, first-boot & GRUB builder
│   └── arch-cachyos/          # Reproducible Arch / CachyOS loop-image builder
└── winlux-launcher/           # Native Rust (eframe/egui) GUI installer & dashboard
```

On Windows after installation:
```text
C:\WinLux\<distro-id>\
├── <distro-id>.iso (or .img)  # Bootable ISO image or persistent Linux root filesystem
├── <distro-id>.ico            # Distro emblem used by the Desktop shortcut
├── install.json               # Provisioning / ISO config
├── winlux-meta.json           # Metadata read by WinLux Dashboard
├── boot-guid.txt              # Registered UEFI firmware boot entry GUID
├── grub.cfg                   # Backup copy of generated GRUB config
└── Launch <Distro Name>.cmd   # One-shot reboot launcher script
```

On the FAT32 EFI System Partition:
```text
\EFI\WinLux-<distro-id>\
├── grubx64.efi                # Standalone GRUB UEFI loader
└── grub.cfg                   # UUID-anchored loop/ISO boot configuration
```

---

## Supported Distros (Catalog)

| Distro | Family | Default Desktop | ISO Preset | Min / Rec Size (Loop) |
| :--- | :--- | :--- | :--- | :--- |
| **CachyOS** | Arch | KDE Plasma / Minimal | `archiso` / `loopback.cfg` | 16 / 32 GiB |
| **Ubuntu 24.04 LTS** | Debian | GNOME | Casper / `loopback.cfg` | 16 / 32 GiB |
| **Fedora Workstation** | Fedora | GNOME | Dracut Live | 16 / 32 GiB |
| **Arch Linux** | Arch | Minimal / Custom | `archiso` | 12 / 24 GiB |
| **Debian 12 Bookworm** | Debian | GNOME / Xfce | Debian Live | 12 / 24 GiB |
| **Linux Mint** | Debian | Cinnamon | Casper / `loopback.cfg` | 16 / 32 GiB |
| **Custom Linux Image** | Custom | User-Defined | Auto / Any preset | 12 / 32 GiB |

---

## Building the Launcher

```bash
cd winlux-launcher
cargo test
cargo build --release
```

Cross-compiling for Windows (from Linux with `x86_64-pc-windows-msvc` or MinGW):
```bash
cargo build --release --target x86_64-pc-windows-msvc
```

---

## Building a Loop-Ready Distro Bundle

See [distro-builder/README.md](distro-builder/README.md) for the universal bundle specification and builder usage:

```bash
cd distro-builder/arch-cachyos
./build-distro.sh --distro cachyos --desktop kde --size-gib 14 --dry-run
```

---

## Safety Notes

- Disable **Windows Fast Startup** (`Settings & Tools → Disable Fast Startup`, or `powercfg /h off`) before mounting NTFS read-write from Linux.
- Turn **Secure Boot OFF** in your UEFI/BIOS before booting stock `.iso` images or unsigned GRUB loaders.
- Avoid enabling BitLocker on the drive hosting loop/ISO images (or disable it first). Ensure the drive is fully decrypted before booting Linux.
- WinLux never alters your Windows boot manager default — it always appends entries with `/addlast` and uses one-shot `bootsequence` for launches.

## License

MIT — see [LICENSE](LICENSE).

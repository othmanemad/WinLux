# WinLux

**Universal Linux-on-Windows Installer & Launcher ("Wubi 2.0" for UEFI + Secure Boot)**

WinLux lets you install full, persistent Linux distributions onto a Windows PC — either inside a resizable **Wubi-style loop image** (`C:\WinLux\<distro>\<distro>.img`, no repartitioning required) or on a **dedicated non-Windows drive** — and automatically adds each distro's **own icon to your Windows Desktop**.

Double-click a distro's Desktop icon to perform a one-shot UEFI reboot directly into Linux (`bcdedit /set {fwbootmgr} bootsequence {GUID}`). Windows always stays your default OS, so a normal reboot returns straight to Windows.

---

## Features

- **Multi-Distro Desktop Icons:** Every installed distro gets its own `.ico` Windows Desktop shortcut (`Launch CachyOS`, `Launch Ubuntu`, `Launch Fedora`, etc.).
- **Zero Repartitioning (Loop Mode):** Installs into a sparse-friendly ext4/btrfs loop image inside Windows NTFS (`C:\WinLux\<id>\<id>.img`).
- **Dedicated Drive Mode:** Optional full-drive install for a second SSD/USB.
- **Secure Boot Ready:** Supports optional `shimx64.efi` + `mmx64.efi` + MOK-signed GRUB & kernel bundles.
- **Distro-Agnostic Bundle Format:** Ships a curated catalog (`catalog/distros.json`) plus local `.img.zst` bundle import and open-source builder scripts (`distro-builder/`).
- **Clean Uninstall:** Removes the distro's BCD entry, `\EFI\WinLux-<id>\` folder, Desktop shortcut, and `C:\WinLux\<id>\` directory cleanly.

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
├── <distro-id>.img            # Persistent Linux root filesystem
├── <distro-id>.ico            # Distro emblem used by the Desktop shortcut
├── install.json               # First-boot provisioning config (user, hostname, mounts)
├── winlux-meta.json           # Metadata read by WinLux Dashboard
├── boot-guid.txt              # Registered UEFI firmware boot entry GUID
└── Launch <Distro Name>.cmd   # One-shot reboot launcher script
```

On the FAT32 EFI System Partition:
```text
\EFI\WinLux-<distro-id>\
├── grubx64.efi                # Standalone GRUB UEFI loader
└── grub.cfg                   # UUID-anchored loop boot configuration
```

---

## Supported Distros (Catalog)

| Distro | Family | Default Desktop | Min / Rec Size |
| :--- | :--- | :--- | :--- |
| **CachyOS** | Arch | KDE Plasma / Minimal | 16 / 32 GiB |
| **Ubuntu 24.04 LTS** | Debian | GNOME | 16 / 32 GiB |
| **Fedora Workstation** | Fedora | GNOME | 16 / 32 GiB |
| **Arch Linux** | Arch | Minimal / Custom | 12 / 24 GiB |
| **Debian 12 Bookworm** | Debian | GNOME / Xfce | 12 / 24 GiB |
| **Linux Mint** | Ubuntu | Cinnamon | 16 / 32 GiB |
| **Custom Linux Image** | Custom | Any (`.img.zst` + manifest) | 12 / 32 GiB |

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
./build-distro.sh --distro cachyos --desktop kde --size-gib 12 --dry-run
```

---

## Safety Notes

- Disable **Windows Fast Startup** (`Control Panel → Power Options`) before mounting NTFS read-write from Linux.
- Turn **Secure Boot** OFF! (This ensures nothing goes wrong!)
- Avoid enabling BitLocker on the drive hosting loop images (or disable it first). Make sure the drive is fully decrypted before booting the installed OS! 
- WinLux never alters your Windows boot manager default — it always appends entries with `/addlast` and uses one-shot `bootsequence` for launches.

## License

MIT — see [LICENSE](LICENSE).

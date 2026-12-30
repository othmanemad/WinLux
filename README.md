# WinLux

**Universal Linux-on-Windows Installer & Launcher ("Wubi 2.0" for UEFI)**

**Persistent bundles** - work in progress 

WinLux lets you boot and install Linux distributions directly from a Windows PC — using either a **standard Linux `.iso` image** (most common) or a persistent **Wubi-style `.img.zst` loop bundle** (`C:\WinLux\<distro>\<distro>.img`, zero repartitioning required) — and automatically adds each distro's **own icon to your Windows Desktop**.

Double-click a distro's Desktop icon to perform a one-shot UEFI reboot directly into Linux (`bcdedit /set {fwbootmgr} bootsequence {GUID}`). Windows always stays your default OS, so a normal reboot returns straight to Windows.

---

## Screenshots

| Dashboard & Installed Ones | Install Distro Wizard |
| :---: | :---: |
| ![WinLux Dashboard and Installed Ones](assets/screenshots/dashboard.png) | ![WinLux Install Distro Wizard](assets/screenshots/install.png) |
| **Two-Step Confirmed Uninstall** | **Settings & Tools** |
| ![WinLux Two-Step Confirmed Uninstall](assets/screenshots/uninstall.png) | ![WinLux Settings and Tools](assets/screenshots/settings.png) |

---

## Features

- **Full Persistent Desktops, Drivers, Account Setup & Bazzite SELinux Fix (v0.12.0):** Fixed Bazzite/Fedora/Nobara loop-image SELinux boot errors (`selinux=0` + `SELINUX=disabled`), upgraded all persistent bundles with full Wi-Fi/Bluetooth/audio/GPU drivers, modern Breeze SDDM theming, and everyday apps (Firefox, Kate/Text Editor, archive/image/screenshot tools), added Ubuntu `/mnt/host` initramfs move, and added a **Password** field + SDDM/GDM auto-login provisioning (with automatic password scrubbing from `install.json` after first boot).
- **Intuitive Bundle Downloader & CDN-Direct Updater (v0.11.0):** Live streaming progress bar with byte counter (`Downloaded / Total`), transfer speed (`MB/s`), smoothed **ETA**, 3-stage pipeline indicator (`Download • Assemble • Verify SHA-256`), automatic resume of verified parts, one-click **Cancel Download**, and a faster CDN-direct self-updater that avoids GitHub REST API rate limits.
- **Startup Install Mode Guide & Quick Update Check (v0.10.0):** Shows a closeable welcome box on launch clearly explaining when to pick a **Persistent Bundle (`.img.zst`)** vs. an **ISO Image (`.iso`)**, links directly to our [distro-builder guide](https://github.com/pittyright-sudo/WinLux/tree/main/distro-builder) for building custom persistent bundles, and adds an always-visible **`Check for updates`** button beside the version tag at the bottom-left.
- **Persistent-Install Banner & Clear Download UX (v0.9.0):** Clear guidance banner on the **Install a Linux Distro** page explaining to choose **Unofficial Persistent Bundle** for permanent sessions where all files and folders stay saved across logins, plus the renamed **`Download location`** picker with source-verification links.
- **Smart Update-Available Button (v0.9.0):** Silently checks on startup (read-only SHA-256 comparison) and shows the bottom-left **`Update Available`** button with a custom vector arrow icon **only** when a newer build is available — still strictly user-triggered, plus a manual **Check for Updates** button in **Settings & Tools**.
- **Unofficial Persistent Bundles (v0.8.0):** One-click in-app download & SHA-256 verification for **100% persistent** `.img.zst` loop installs (**CachyOS**, **Ubuntu 24.04 LTS**, **Fedora 41**, **Nobara 41**, and **Bazzite**) — all files, apps, drivers, and updates save permanently across reboots.
- **Universal NTFS+ISO9660 GRUB Auto-Loader (v0.8.0):** Automatically ships & caches a standalone `winlux-grubx64.efi` with `ntfs`, `iso9660`, `ext2`, `btrfs`, `loopback`, and `${cmdpath}/grub.cfg` built in so ISO installs no longer drop to the `grub>` command line.
- **Storage Size Slider with Safety Bounds (v0.7.0):** Choose your exact storage size in **both** ISO and Bundle modes with clear **Min needed**, **Recommended**, and **Max safe** badges (always keeping 4 GiB headroom on the Windows drive), quick-select presets (`Min`, `Rec`, `64 GiB`, `128 GiB`), and an optional sparse `<id>-storage.img` file reservation for ISO installs.
- **Hardened Windows OS Wipe Protection (v0.7.0):** Both the UI lockout and backend pre-wipe verification inspect every partition on a target physical disk and permanently refuse to wipe any disk containing Windows (`\Windows\System32\ntoskrnl.exe`), the active OS drive, an EFI system partition, a boot partition, or a recovery partition.
- **Standard `.iso` Image Support (v0.2.0+):** Pick any official Linux `.iso` (Ubuntu, Linux Mint, Fedora, Arch Linux, CachyOS, Debian, or custom). WinLux inspects the ISO on Windows, detects the volume label and boot preset (`loopback.cfg`, Casper, `archiso`, Dracut Live, Debian Live), generates a UUID-anchored GRUB loopback config, and optionally copies the ISO into `WinLux\<id>\` for safekeeping. *(Note: standard `.iso` images boot a **read-only live session/installer** — changes in RAM reset on reboot unless you install onto a secondary drive or format & mount the optional `<id>-storage.img` file inside Linux.)*
- **Non-Windows Drive Installs (v0.3.0):** Install **Loop / ISO images** onto any secondary internal or removable **USB** volume without erasing data, **or** perform a full **Dedicated Whole-Drive** GPT install (512 MiB FAT32 standalone EFI + NTFS ISO data or raw Linux root partition) onto any non-Windows physical disk with OS-disk lockouts and explicit `ERASE DISK N` confirmation.
- **Persistent Loop Mode (`.img.zst` Bundles):** Extracts a **100% persistent** `ext4`/`btrfs` Linux root image onto Windows or secondary drives — all files, apps, drivers, and updates save automatically across reboots, with full first-boot user/hostname provisioning.
- **AMOLED True-Black UI (v0.5.0):** Pure `#000000` OLED-friendly theme, custom vector-painted indicators (zero missing glyph boxes), real WinLux titlebar/taskbar icon, responsive 2-column distro cards & full-width source tabs (zero clipping), fixed top-down System Health sidebar card, and fluid 3-zone wizard layout.
- **Post-Install Script Support (v0.4.0):** Attach any supported script (`.sh`, `.bash`, `.py`, `.pl`, `.zsh`) during Step 2 to automate software/driver installs or tweaks. WinLux automatically converts Windows CRLF endings to Unix LF, stages it in `post-install\`, and wires first-boot execution (user terminal autostart or root systemd service + Desktop re-run shortcut) for `.img.zst` bundles.
- **Multi-Distro Desktop Icons:** Every installed distro gets its own `.ico` Windows Desktop shortcut (`Launch CachyOS`, `Launch Ubuntu`, `Launch Fedora`, etc.).
- **Clean Uninstall:** Removes the distro's BCD entry, `\EFI\WinLux-<id>\` folder, Desktop shortcut, and `WinLux\<id>\` metadata directory cleanly.

---

## Quick Start — Step-by-Step Guide (For Everyone)

> **New to Linux or dual-booting?** Follow the steps below carefully — in **Loop Image** mode, WinLux does **not** repartition or erase your Windows drive, and Windows always stays your default OS.

### Before You Start (Checklist)

1. **Download WinLux:** Grab **`WinLux.exe`** (or **`WinLux-vX.Y.Z-win64.zip`**) from the [latest GitHub Release](https://github.com/pittyright-sudo/WinLux/releases/latest).
   - *Optional integrity check (PowerShell):* compare `Get-FileHash -Algorithm SHA256 .\WinLux.exe` against `SHA256SUMS.txt` from the same release.
2. **Download a Linux image:**
   - **Easiest (most common):** Download an official **`.iso`** file from your distro's website (Ubuntu, Linux Mint, Fedora, CachyOS, Arch Linux, Debian).
   - **Persistent loop image (power users):** Prepare or build a WinLux **`.img.zst` bundle** (`rootfs.img.zst`, `winlux-manifest.json`, `winlux-grubx64.efi`).
3. **Disable Windows Fast Startup:**
   - Either open WinLux → **Settings & Tools** → **Disable Fast Startup (`powercfg /h off`)**, **or** turn it off in **Control Panel → Power Options → Choose what the power buttons do**.
   - *Why?* Fast Startup leaves your Windows NTFS drive in a hibernated state that Linux refuses to mount read-write cleanly.
4. **Turn Secure Boot OFF in your PC's UEFI/BIOS** *(required for stock `.iso` images and unsigned GRUB loaders)*.
5. **Check BitLocker:** Make sure the drive where you plan to store the Linux image is **decrypted / BitLocker disabled**.

### Step 1 — Open WinLux & Choose a Distro + Source

1. Double-click **`WinLux.exe`** and accept the **Administrator (UAC)** prompt *(elevation is required to register the UEFI boot entry and mount the EFI System Partition)*.
2. Click **Install Distro** (or **+ Install Distro**).
3. Use the search bar or family pills (**All**, **Arch**, **Debian**, **Fedora**, **Custom**) and click the card matching your distro.
4. Under **Installation Source**:
   - **ISO Image (`.iso`) — Most Common:** Click **Browse .iso...** and pick your downloaded `.iso`. WinLux automatically inspects it and detects its volume label, kernel/initrd, and boot preset.
   - **WinLux Bundle (`.img.zst`):** Click **Browse Folder...** and select the folder containing `rootfs.img.zst`, `winlux-manifest.json`, and `winlux-grubx64.efi`.
5. Wait until the source badges turn green (**`✓ Source ready to configure`**), then click **Next: Storage & Options →**.

### Step 2 — Pick Where to Install & Options

1. Choose an **Install Mode**:
   - **Loop Image on Any Drive (Recommended — Keep Existing Data):** Select `C:\`, a secondary internal drive (`D:\`), or a USB drive (`[USB]`). All existing files stay untouched.
     - *Storage Size slider (ISO & Bundle):* Shows **Min needed**, **Recommended**, and **Max safe** (keeps 4 GiB free headroom on Windows) plus quick-select buttons (`Min`, `Rec`, `64 GiB`, `128 GiB`).
     - *ISO mode:* Boots the distro's read-only **live session/installer** (changes in RAM reset on reboot). Keep **Copy .iso into the WinLux folder** checked so moving/deleting your Downloads copy later won't break booting, and optionally reserve a sparse `<id>-storage.img` file (format & mount manually in Linux — see `storage-README.txt`).
     - *Bundle mode (`.img.zst`):* **Full persistent install** — all files, apps, drivers, and updates save automatically across reboots. Pick your **Root Filesystem** (`ext4` is easiest to resize; `btrfs` supports snapshots/zstd).
   - **Dedicated Whole Drive (Erase Non-Windows Disk):** Select a spare secondary SSD/HDD or USB drive *(disks containing Windows OS, EFI system, boot, or recovery partitions and read-only drives are permanently locked and verified before wiping)*. To unlock installing, check the acknowledgment box and type **`ERASE DISK N`** (matching the selected disk number).
2. *(Bundle mode only)* Fill in your **Username** (lowercase, no spaces), **Hostname**, **Timezone**, and **Keymap**.
   - *(ISO mode boots into the distro's own live session/installer, so Linux account setup is skipped.)*
3. Leave **Add distro icon shortcut to Windows Desktop** checked.
4. *(Optional)* Under **Post-Install Script (Optional)**, click **Browse Script...** to attach any **`.sh`**, **`.bash`**, **`.py`**, **`.pl`**, or **`.zsh`** file (for installing apps, drivers, or tweaks). WinLux automatically converts Windows line endings (`CRLF`) to Unix (`LF`).
   - *Bundle mode:* Choose **Auto-run on first boot** and whether to run as **Normal User** *(opens a terminal on first login — recommended)* or **Root** *(unattended background service after network is online)*.
   - *ISO mode:* The script is staged in `WinLux\<id>\post-install\` (along with a `README.txt`) so you can run it right after booting.
5. Click **Next: Review & Install →**.

### Step 3 — Review & Install

1. Check the **Installation Summary** and **Pre-flight Checklist**.
2. Fix any red **`✕`** items (if shown) and review any amber **`⚠`** reminders (Fast Startup / Secure Boot).
3. Click **Install \<Distro Name\>** and wait for the progress bar and log console to reach `100%`.
   - *(Tip: Experienced users can click **Export Dry-Run JSON** first to inspect the exact `install.json` before making changes.)*

### Step 4 — Boot Into Linux & Return to Windows

- **Boot Linux:** Double-click **`Launch <Distro Name>`** on your **Windows Desktop** *(or open WinLux → **Installed Distros** → **Launch → Confirm Reboot?**)*. Your PC performs a **one-shot UEFI reboot** straight into Linux.
- **Return to Windows:** Simply **reboot normally** inside Linux. Because WinLux registers every distro with `/addlast` and uses `bootsequence` for launches, Windows always remains your default OS.

### Step 5 — Uninstalling Cleanly

1. Open WinLux and either scroll to **`Installed Ones`** at the bottom of the Homepage **or** open the **`Uninstall`** tab in the sidebar.
2. Click **`Uninstall`** next to the distro you want to remove.
3. Confirm **twice**:
   - First click: **`Confirm Uninstall (1/2)?`**
   - Second click: **`Final Confirm: Uninstall Now (2/2)`**
4. WinLux cleanly removes the UEFI boot entry, `\EFI\WinLux-<id>\`, Desktop shortcut, and `WinLux\<id>\` metadata folder without touching Windows *(for **Dedicated Whole Drive** installs, WinLux intentionally leaves the physical disk untouched rather than wiping it unexpectedly)*.

---

## Advanced & Power-User Workflows

### ISO Boot Presets & Custom NTFS GRUB EFI

In Step 1–2, WinLux auto-detects and generates UUID-anchored GRUB `loopback` entries for:
- **`loopback.cfg` (Standard)** — preferred when `/boot/grub/loopback.cfg` exists inside the ISO.
- **Ubuntu / Mint (Casper)** — `boot=casper iso-scan/filename=$iso_path`.
- **Arch / CachyOS (`archiso`)** — `img_dev=/dev/disk/by-uuid/<UUID> img_loop=$iso_path`.
- **Fedora (Dracut Live)** — `iso-scan/filename=$iso_path root=live:CDLABEL=<LABEL> rd.live.image`.
- **Debian Live** — `boot=live findiso=$iso_path components`.

You can manually override the detected preset in Step 2. If a stock ISO's built-in EFI loader lacks `ntfs` or `loopback` modules, expand **Optional: Custom NTFS GRUB EFI** in Step 1 and point it to a standalone NTFS-capable `winlux-grubx64.efi` (or place one beside `WinLux.exe` for automatic discovery).

### Persistent Loop & Dedicated-Drive `.img.zst` Bundles

- **Loop Image Mode:** Extracts `rootfs.img.zst` to `<Drive>:\WinLux\<id>\<id>.img` and expands it to your chosen size. On first boot, `winlux-firstboot.py` grows the `ext4`/`btrfs` filesystem online to fill the image.
- **Dedicated Whole-Drive Mode:** Partitions the selected non-Windows disk as **GPT**:
  - **Partition 1:** `512 MiB` FAT32 ESP (`\EFI\BOOT\BOOTX64.EFI` + `\EFI\WinLux-<id>\` — independently bootable from UEFI boot menu).
  - **Partition 2:** NTFS data partition holding the `.iso` (in ISO mode), **or** raw Linux root partition written directly to `\\.\PhysicalDriveN` in 4 MiB sector-aligned chunks (in Bundle mode).
- **Pre-Install Audit:** Use **Export Dry-Run JSON** on Step 3 to inspect the exact `winlux-<id>-dryrun.json` (`install.json` schema v2) before writing anything to disk.

### Post-Install Script Execution Details

- **Normalization & Staging:** Scripts are stripped of `\r` bytes and staged at `<InstallDir>\post-install\<filename>` (plus on the dedicated data partition in Dedicated Whole-Drive ISO mode) alongside `README.txt`.
- **Bundle First-Boot Runner (`distro-builder/common/winlux-firstboot.py`):**
  - Installs the script at `/usr/local/share/winlux/post-install/<filename>` (`0755`) and a wrapper at `/usr/local/bin/winlux-run-postinstall` (supports `--once`).
  - Always creates **`~/Desktop/Run-Post-Install.desktop`** so you can re-run the script manually anytime.
  - **Normal User mode (`run_as: "user"`):** Creates `/etc/xdg/autostart/winlux-postinstall.desktop` (launches `alacritty`, `konsole`, `gnome-terminal`, `xfce4-terminal`, or `xterm` once on first login; log: `~/.local/state/winlux/postinstall.log`).
  - **Root mode (`run_as: "root"`):** Enables `winlux-postinstall.service` (`After=network-online.target`, guarded by `/var/lib/winlux/postinstall-done`; log: `/var/log/winlux-postinstall.log`).

### Quick Troubleshooting

| Issue | Likely Cause | Fix |
| :--- | :--- | :--- |
| Boot blocked / "Invalid signature" on startup | Secure Boot is still enabled | Enter UEFI/BIOS and set **Secure Boot → Disabled** (or use a signed MOK bundle) |
| Linux mounts Windows drive read-only / refuses | Windows Fast Startup left NTFS dirty | Boot Windows → WinLux **Settings & Tools → Disable Fast Startup** (or `powercfg /h off`) and run `chkdsk C:` |
| Stock `.iso` drops to `grub>` or can't see NTFS | Built-in ISO EFI loader lacks `ntfs`/`loopback` modules | Supply a standalone NTFS-capable `winlux-grubx64.efi` in Step 1 (**Optional: Custom NTFS GRUB EFI**) |
| Desktop icon missing or broken | OneDrive moved Desktop or shortcut deleted | Open WinLux → **Installed Distros** → click **Desktop Icon** to recreate it |
| Want to verify download integrity | Best practice before running elevated binary | Run `Get-FileHash -Algorithm SHA256 .\WinLux.exe` in PowerShell and compare to `SHA256SUMS.txt` |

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

## Credits & Inspiration

- **Wubi** & **[wubiuefi](https://github.com/hakuna-m/wubiuefi)** — original inspiration for zero-partitioning, loop-image Linux-on-Windows installs.
- **[GNU GRUB 2](https://www.gnu.org/software/grub/)** — UEFI NTFS and `loopback` ISO / loop-image booting.
- **Linux Kernel (`ntfs3`) & Live-Boot Ecosystems** — native in-kernel `ntfs3` support and upstream live-boot standards (`loopback.cfg`, Casper, `archiso`, Dracut Live, Debian Live).
- **Open-Source Rust Crates** — [egui / eframe](https://github.com/emilk/egui), [rfd](https://github.com/PolyMeilex/rfd), [serde](https://serde.rs/), and [zstd](https://github.com/facebook/zstd).

## Legal, Licensing & Trademarks

- **No Affiliation / Trademark Notice:** WinLux is an independent open-source project and is **not** affiliated with, sponsored by, or endorsed by Microsoft, Canonical (Ubuntu), Red Hat / Fedora Project, Arch Linux, CachyOS, Nobara Project, Universal Blue / Bazzite, Debian, Linux Mint, or any other operating system or distribution. All product names, trademarks, and logos belong to their respective owners and are used solely for identification and compatibility purposes.
- **Unofficial Persistent Bundles:** Prebuilt `.img.zst` persistent bundles published via WinLux are **unofficial, reproducible community builds** assembled automatically from official upstream package repositories using the open-source scripts in [`distro-builder/`](distro-builder/) and [`.github/workflows/build-bundles.yml`](.github/workflows/build-bundles.yml).
- **Upstream Open-Source Licenses:** All software packages contained inside any persistent bundle remain licensed under their respective upstream open-source licenses (GPLv2/v3, LGPL, MIT, Apache-2.0, BSD, etc.). Corresponding source code is hosted and maintained by each package's upstream project and distribution repository.
- **Bring Your Own Image / Self-Build:** You can always boot official upstream `.iso` images directly or build your own persistent bundles locally or in your own GitHub Actions fork using `distro-builder/`.
- **No Warranty:** WinLux and its scripts are provided **"AS IS"** without warranty of any kind, express or implied, under the MIT License.

## License

MIT — see [LICENSE](LICENSE).

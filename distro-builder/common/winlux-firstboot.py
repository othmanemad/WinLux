#!/usr/bin/env python3
"""
WinLux universal first-boot provisioner.
- Grows ext4/btrfs root filesystem online to fill its loop image or dedicated disk.
- Applies install.json (hostname, timezone, keymap, user, wheel/sudo, optional autologin,
  and extra Windows drive mounts).
"""

import json
import os
import pwd
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Optional

MARKER = Path("/var/lib/winlux/configured")


def run(cmd, check=True):
    print("+", " ".join(cmd), flush=True)
    return subprocess.run(cmd, check=check)


def grow_root_fs():
    try:
        src = subprocess.check_output(["findmnt", "-no", "SOURCE", "/"], text=True).strip()
        fstype = subprocess.check_output(["findmnt", "-no", "FSTYPE", "/"], text=True).strip()
    except Exception as exc:
        print(f"Skipping root resize: {exc}", flush=True)
        return
    if fstype == "ext4" and src:
        run(["resize2fs", src], check=False)
    elif fstype == "btrfs":
        run(["btrfs", "filesystem", "resize", "max", "/"], check=False)


def cmdline_loop_dir(host_mount="/mnt/host") -> Optional[Path]:
    try:
        cmdline = Path("/proc/cmdline").read_text()
    except Exception:
        return None
    m = re.search(r"\bwinlux_loop=(\S+)", cmdline)
    if not m:
        return None
    loop_path = m.group(1).strip('"').strip("'")
    if not loop_path.startswith("/"):
        return None
    parent = Path(loop_path).parent
    if str(parent) in ("", "/"):
        return None
    return Path(host_mount.rstrip("/")) / str(parent).lstrip("/")


def find_install_config() -> Optional[Path]:
    candidates = []
    loop_dir = cmdline_loop_dir("/mnt/host")
    if loop_dir:
        candidates.append(loop_dir / "install.json")
    candidates.extend([
        Path("/etc/winlux/install.json"),
        Path("/boot/winlux-install.json"),
    ])
    for p in candidates:
        if p.is_file():
            return p
    return None


def ensure_user(username: str, password: str, autologin: bool):
    try:
        pw = pwd.getpwnam(username)
    except KeyError:
        run(["useradd", "-m", "-G", "wheel,video,audio,input", "-s", "/bin/bash", username])
        if password:
            p = subprocess.Popen(["chpasswd"], stdin=subprocess.PIPE, text=True)
            p.communicate(f"{username}:{password}\n")
        else:
            run(["passwd", "-d", username], check=False)
        pw = pwd.getpwnam(username)

    if autologin:
        dropin = Path("/etc/systemd/system/getty@tty1.service.d")
        dropin.mkdir(parents=True, exist_ok=True)
        (dropin / "autologin.conf").write_text(
            "[Service]\n"
            "ExecStart=\n"
            f"ExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin {username} %I $TERM\n"
        )
        run(["systemctl", "daemon-reload"], check=False)
    return pw


def main():
    grow_root_fs()
    if MARKER.exists():
        return 0

    cfg_path = find_install_config()
    if not cfg_path:
        print("No WinLux install.json found; skipping first-boot provisioning.")
        return 0

    cfg = json.loads(cfg_path.read_text())
    lin = cfg.get("linux", {})
    username = lin.get("username", "user")
    hostname = lin.get("hostname", "winlux-linux")
    timezone = lin.get("timezone", "UTC")
    keymap = lin.get("keymap", "us")
    autologin = bool(lin.get("autologin", False))

    Path("/etc/hostname").write_text(f"{hostname}\n")
    tz_src = Path("/usr/share/zoneinfo") / timezone
    if tz_src.exists():
        tz_dst = Path("/etc/localtime")
        if tz_dst.exists() or tz_dst.is_symlink():
            tz_dst.unlink()
        tz_dst.symlink_to(tz_src)
    Path("/etc/vconsole.conf").write_text(f"KEYMAP={keymap}\n")

    ensure_user(username, "", autologin)

    # Ensure wheel has sudo access cleanly
    sudoers = Path("/etc/sudoers.d/10-winlux-wheel")
    sudoers.parent.mkdir(parents=True, exist_ok=True)
    sudoers.write_text("%wheel ALL=(ALL:ALL) ALL\n")
    os.chmod(sudoers, 0o440)

    MARKER.parent.mkdir(parents=True, exist_ok=True)
    MARKER.write_text("ok\n")
    print(f"WinLux first-boot provisioning complete for {cfg.get('distro_name', 'Linux')}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

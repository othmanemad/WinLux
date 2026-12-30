#!/usr/bin/env python3
"""
WinLux universal first-boot provisioner.
- Grows ext4/btrfs root filesystem online to fill its loop image or dedicated disk.
- Applies install.json (hostname, timezone, keymap, user, wheel/sudo, optional autologin,
  and optional post-install script staging/auto-execution).
"""

import json
import os
import pwd
import re
import shlex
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


def existing_groups(candidates):
    present = set()
    try:
        for line in Path("/etc/group").read_text().splitlines():
            if ":" in line:
                present.add(line.split(":", 1)[0])
    except Exception:
        pass
    return [g for g in candidates if g in present]


def detect_wayland_or_x11_session() -> str:
    preferred = ["plasma", "plasmawayland", "gnome", "gnome-wayland", "gnome-xorg"]
    found = []
    for sdir in (Path("/usr/share/wayland-sessions"), Path("/usr/share/xsessions")):
        if sdir.is_dir():
            for p in sorted(sdir.glob("*.desktop")):
                found.append(p.stem)
    for pref in preferred:
        if pref in found:
            return pref
    return found[0] if found else "plasma"


def configure_desktop_autologin(username: str):
    # SDDM autologin (KDE Plasma / CachyOS / Nobara / Bazzite)
    if Path("/etc/sddm.conf.d").is_dir() or Path("/usr/bin/sddm").exists():
        sddm_dir = Path("/etc/sddm.conf.d")
        sddm_dir.mkdir(parents=True, exist_ok=True)
        session = detect_wayland_or_x11_session()
        (sddm_dir / "20-winlux-autologin.conf").write_text(
            "[Autologin]\n"
            f"User={username}\n"
            f"Session={session}\n"
        )

    # GDM / GDM3 autologin (GNOME / Fedora / Ubuntu)
    for gdm_conf in (Path("/etc/gdm/custom.conf"), Path("/etc/gdm3/custom.conf")):
        if gdm_conf.parent.is_dir():
            txt = gdm_conf.read_text() if gdm_conf.exists() else "[daemon]\n"
            if "[daemon]" not in txt:
                txt = "[daemon]\n" + txt
            lines = [
                ln for ln in txt.splitlines()
                if not re.match(r"^\s*#?\s*(AutomaticLoginEnable|AutomaticLogin)\s*=", ln)
            ]
            out = []
            inserted = False
            for ln in lines:
                out.append(ln)
                if not inserted and ln.strip() == "[daemon]":
                    out.append("AutomaticLoginEnable=True")
                    out.append(f"AutomaticLogin={username}")
                    inserted = True
            gdm_conf.write_text("\n".join(out) + "\n")


def scrub_password_from_config(cfg_path: Path):
    try:
        data = json.loads(cfg_path.read_text())
        if isinstance(data.get("linux"), dict) and "password" in data["linux"]:
            del data["linux"]["password"]
            cfg_path.write_text(json.dumps(data, indent=2) + "\n")
    except Exception as exc:
        print(f"[WARN] Could not scrub password from {cfg_path}: {exc}", flush=True)


def ensure_user(username: str, password: str, autologin: bool):
    eff_password = password if password else "winlux"
    try:
        pw = pwd.getpwnam(username)
    except KeyError:
        groups = existing_groups([
            "wheel", "sudo", "video", "audio", "input",
            "network", "lp", "plugdev", "storage", "render",
        ])
        cmd = ["useradd", "-m", "-s", "/bin/bash"]
        if groups:
            cmd.extend(["-G", ",".join(groups)])
        cmd.append(username)
        run(cmd)
        pw = pwd.getpwnam(username)

    p = subprocess.Popen(["chpasswd"], stdin=subprocess.PIPE, text=True)
    p.communicate(f"{username}:{eff_password}\n")

    if autologin:
        configure_desktop_autologin(username)
        dropin = Path("/etc/systemd/system/getty@tty1.service.d")
        dropin.mkdir(parents=True, exist_ok=True)
        (dropin / "autologin.conf").write_text(
            "[Service]\n"
            "ExecStart=\n"
            f"ExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin {username} %I $TERM\n"
        )
        run(["systemctl", "daemon-reload"], check=False)
    return pw


def setup_post_install(cfg_path: Path, cfg: dict, username: str):
    pi = cfg.get("post_install")
    if not isinstance(pi, dict):
        return
    rel = pi.get("relative_path", "")
    filename = Path(pi.get("filename") or rel).name
    interp = pi.get("interpreter") or "bash"
    run_as = pi.get("run_as") or "user"
    auto_run = bool(pi.get("auto_run", True))

    if not rel or not filename:
        return
    src = cfg_path.parent / rel
    if not src.is_file():
        print(f"[WARN] Post-install script not found at {src}; skipping.", flush=True)
        return

    dst_dir = Path("/usr/local/share/winlux/post-install")
    dst_dir.mkdir(parents=True, exist_ok=True)
    dst_script = dst_dir / filename
    raw = src.read_bytes().replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    dst_script.write_bytes(raw)
    os.chmod(dst_script, 0o755)

    # Wrapper script that supports --once (auto-run) and manual re-runs
    wrapper = Path("/usr/local/bin/winlux-run-postinstall")
    q_interp = shlex.quote(interp)
    q_script = shlex.quote(str(dst_script))
    if run_as == "root":
        done_expr = "/var/lib/winlux/postinstall-done"
        log_expr = "/var/log/winlux-postinstall.log"
    else:
        done_expr = "${HOME}/.local/state/winlux/postinstall-done"
        log_expr = "${HOME}/.local/state/winlux/postinstall.log"

    wrapper_src = (
        "#!/usr/bin/env bash\n"
        "set -uo pipefail\n"
        f'DONE_FILE="{done_expr}"\n'
        f'LOG_FILE="{log_expr}"\n'
        'if [[ "${1:-}" == "--once" && -f "$DONE_FILE" ]]; then\n'
        "  exit 0\n"
        "fi\n"
        'mkdir -p "$(dirname "$DONE_FILE")" "$(dirname "$LOG_FILE")"\n'
        f'echo "==> Running WinLux post-install script: {filename}" | tee -a "$LOG_FILE"\n'
        f"{q_interp} {q_script} 2>&1 | tee -a \"$LOG_FILE\"\n"
        'rc="${PIPESTATUS[0]}"\n'
        'if [[ "$rc" -eq 0 ]]; then\n'
        '  date -u +"%Y-%m-%dT%H:%M:%SZ" >"$DONE_FILE"\n'
        '  echo "[OK] Post-install script finished successfully." | tee -a "$LOG_FILE"\n'
        "else\n"
        '  echo "[WARN] Post-install script exited with code $rc (log: $LOG_FILE)." | tee -a "$LOG_FILE"\n'
        "fi\n"
        'if [[ -t 0 ]]; then\n'
        '  read -r -p "Press Enter to close..." _\n'
        "fi\n"
        'exit "$rc"\n'
    )
    wrapper.write_text(wrapper_src)
    os.chmod(wrapper, 0o755)

    # Always provide a Desktop launcher so the user can re-run the script manually
    try:
        pw = pwd.getpwnam(username)
        desktop_dir = Path(pw.pw_dir) / "Desktop"
        desktop_dir.mkdir(parents=True, exist_ok=True)
        shortcut = desktop_dir / "Run-Post-Install.desktop"
        shortcut.write_text(
            "[Desktop Entry]\n"
            f"Name=Run Post-Install ({filename})\n"
            "Comment=Run the script attached during WinLux installation\n"
            "Exec=/usr/local/bin/winlux-run-postinstall\n"
            "Icon=utilities-terminal\n"
            "Terminal=true\n"
            "Type=Application\n"
            "Categories=System;Utility;\n"
        )
        os.chmod(shortcut, 0o755)
        os.chown(desktop_dir, pw.pw_uid, pw.pw_gid)
        os.chown(shortcut, pw.pw_uid, pw.pw_gid)
    except Exception as exc:
        print(f"[WARN] Could not create Desktop post-install shortcut: {exc}", flush=True)

    if not auto_run:
        print(f"Staged post-install script {filename} (manual run only).", flush=True)
        return

    if run_as == "root":
        unit = Path("/etc/systemd/system/winlux-postinstall.service")
        unit.write_text(
            "[Unit]\n"
            f"Description=WinLux Post-Install Script ({filename})\n"
            "After=network-online.target\n"
            "Wants=network-online.target\n"
            "ConditionPathExists=!/var/lib/winlux/postinstall-done\n\n"
            "[Service]\n"
            "Type=oneshot\n"
            "ExecStart=/usr/local/bin/winlux-run-postinstall --once\n\n"
            "[Install]\n"
            "WantedBy=multi-user.target\n"
        )
        run(["systemctl", "enable", "winlux-postinstall.service"], check=False)
        print(f"Enabled root first-boot service for {filename}.", flush=True)
    else:
        autostart_dir = Path("/etc/xdg/autostart")
        autostart_dir.mkdir(parents=True, exist_ok=True)
        autostart = autostart_dir / "winlux-postinstall.desktop"
        autostart.write_text(
            "[Desktop Entry]\n"
            f"Name=WinLux Post-Install ({filename})\n"
            "Comment=Runs user post-install script once on first desktop login\n"
            "Exec=sh -c 'for t in alacritty konsole gnome-terminal xfce4-terminal xterm; do "
            'if command -v "$t" >/dev/null 2>&1; then '
            'case "$t" in gnome-terminal) exec "$t" -- /usr/local/bin/winlux-run-postinstall --once ;; '
            '*) exec "$t" -e /usr/local/bin/winlux-run-postinstall --once ;; esac; fi; done; '
            "exec /usr/local/bin/winlux-run-postinstall --once'\n"
            "Terminal=false\n"
            "Type=Application\n"
            "X-GNOME-Autostart-enabled=true\n"
        )
        os.chmod(autostart, 0o644)
        print(f"Enabled user first-login autostart for {filename}.", flush=True)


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
    password = lin.get("password", "")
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

    ensure_user(username, password, autologin)
    scrub_password_from_config(cfg_path)

    # Ensure wheel and sudo groups have sudo access cleanly across all distro families
    sudoers = Path("/etc/sudoers.d/10-winlux")
    sudoers.parent.mkdir(parents=True, exist_ok=True)
    sudoers.write_text("%wheel ALL=(ALL:ALL) ALL\n%sudo ALL=(ALL:ALL) ALL\n")
    os.chmod(sudoers, 0o440)

    # Ensure networking & bluetooth services are enabled if installed
    for svc in ("NetworkManager.service", "bluetooth.service"):
        run(["systemctl", "enable", svc], check=False)

    setup_post_install(cfg_path, cfg, username)

    MARKER.parent.mkdir(parents=True, exist_ok=True)
    MARKER.write_text("ok\n")
    print(f"WinLux first-boot provisioning complete for {cfg.get('distro_name', 'Linux')}.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

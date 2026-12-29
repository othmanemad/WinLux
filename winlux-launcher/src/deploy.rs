use crate::catalog::DistroEntry;
use crate::model::{
    generate_grub_cfg, generate_iso_grub_cfg, InstallMode, InstallSourceKind, InstalledDistro,
    IsoProbeInfo, WinLuxState,
};
use crate::sysprobe::BundleArtifacts;
use anyhow::{Context, Result};
#[cfg(windows)]
use anyhow::bail;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone)]
pub enum DeployEvent {
    Progress { frac: f32, label: String },
    Log(String),
    Finished(InstalledDistro),
    Failed(String),
}

pub fn build_launch_cmd_script(distro_name: &str, boot_guid: &str) -> String {
    format!(
        "@echo off\r\n\
         setlocal\r\n\
         set \"WINLUX_SELF=%~f0\"\r\n\
         net session >nul 2>&1\r\n\
         if %errorLevel% neq 0 (\r\n\
           powershell -NoProfile -Command \"Start-Process -FilePath $env:WINLUX_SELF -Verb RunAs\"\r\n\
           exit /b\r\n\
         )\r\n\
         echo Rebooting once into {distro_name}...\r\n\
         bcdedit /set {{fwbootmgr}} bootsequence {boot_guid}\r\n\
         if %errorLevel% neq 0 (\r\n\
           echo Failed to schedule one-shot UEFI boot entry.\r\n\
           pause\r\n\
           exit /b 1\r\n\
         )\r\n\
         shutdown /r /t 0\r\n"
    )
}

pub fn extract_zst_to_file(src: &Path, dst: &Path, tx: &Sender<DeployEvent>) -> Result<u64> {
    let total_in = fs::metadata(src)?.len().max(1);
    let in_file = File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut decoder = zstd::stream::Decoder::new(in_file)?;
    let mut out_file = File::create(dst).with_context(|| format!("create {}", dst.display()))?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut written: u64 = 0;
    let mut last_pct: u32 = 0;
    loop {
        let n = decoder.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out_file.write_all(&buf[..n])?;
        written += n as u64;
        // Approximate progress assuming ~3x compression ratio
        let est = ((written as f64 / (total_in as f64 * 3.0)).min(0.99) * 100.0) as u32;
        if est >= last_pct + 4 {
            last_pct = est;
            let _ = tx.send(DeployEvent::Progress {
                frac: 0.10 + (est as f32 / 100.0) * 0.60,
                label: format!(
                    "Extracting root filesystem ({:.2} GiB)...",
                    written as f64 / (1024.0 * 1024.0 * 1024.0)
                ),
            });
        }
    }
    out_file.flush()?;
    Ok(written)
}

fn copy_file_with_progress(src: &Path, dst: &Path, tx: &Sender<DeployEvent>) -> Result<u64> {
    let total = fs::metadata(src)?.len().max(1);
    let mut in_file = File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut out_file = File::create(dst).with_context(|| format!("create {}", dst.display()))?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut copied: u64 = 0;
    let mut last_pct: u32 = 0;
    loop {
        let n = in_file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out_file.write_all(&buf[..n])?;
        copied += n as u64;
        let pct = ((copied as f64 / total as f64).min(1.0) * 100.0) as u32;
        if pct >= last_pct + 2 || copied == total {
            last_pct = pct;
            let _ = tx.send(DeployEvent::Progress {
                frac: 0.10 + (pct as f32 / 100.0) * 0.62,
                label: format!(
                    "Copying ISO image ({:.2} / {:.2} GiB — {}%)...",
                    copied as f64 / (1024.0 * 1024.0 * 1024.0),
                    total as f64 / (1024.0 * 1024.0 * 1024.0),
                    pct
                ),
            });
        }
    }
    out_file.flush()?;
    Ok(copied)
}

pub fn deploy_distro(
    state: WinLuxState,
    entry: DistroEntry,
    artifacts: BundleArtifacts,
    tx: Sender<DeployEvent>,
) {
    if let Err(err) = deploy_inner(&state, &entry, &artifacts, &tx) {
        let _ = tx.send(DeployEvent::Log(format!("ERROR: {err:#}")));
        let _ = tx.send(DeployEvent::Failed(format!("{err:#}")));
    }
}

pub fn deploy_iso_distro(
    state: WinLuxState,
    entry: DistroEntry,
    iso_info: IsoProbeInfo,
    tx: Sender<DeployEvent>,
) {
    if let Err(err) = deploy_iso_inner(&state, &entry, &iso_info, &tx) {
        let _ = tx.send(DeployEvent::Log(format!("ERROR: {err:#}")));
        let _ = tx.send(DeployEvent::Failed(format!("{err:#}")));
    }
}

fn deploy_iso_inner(
    state: &WinLuxState,
    entry: &DistroEntry,
    iso_info: &IsoProbeInfo,
    tx: &Sender<DeployEvent>,
) -> Result<()> {
    let src_iso = PathBuf::from(state.iso_source_path.trim());
    if !src_iso.is_file() {
        anyhow::bail!("ISO file not found: {}", src_iso.display());
    }

    let _ = tx.send(DeployEvent::Progress {
        frac: 0.05,
        label: "Preparing installation directory...".to_string(),
    });
    let install_dir = PathBuf::from(&state.install_folder);
    fs::create_dir_all(&install_dir)
        .with_context(|| format!("create {}", install_dir.display()))?;
    let _ = tx.send(DeployEvent::Log(format!(
        "Install dir: {}",
        install_dir.display()
    )));

    // 1. Save distro icon for Desktop shortcut
    let ico_dst = install_dir.join(format!("{}.ico", state.distro_id));
    fs::write(&ico_dst, entry.icon_ico_bytes())?;
    let _ = tx.send(DeployEvent::Log(format!(
        "Saved distro icon: {}",
        ico_dst.display()
    )));

    // 2. Write install.json
    let cfg_json = serde_json::to_string_pretty(&state.to_install_config())?;
    fs::write(install_dir.join("install.json"), cfg_json)?;

    // 3. Copy ISO if requested, otherwise reference it in-place
    let dst_iso_path = PathBuf::from(state.iso_windows_path());
    let iso_bytes = if state.iso_copy_to_install_dir {
        if src_iso != dst_iso_path {
            let _ = tx.send(DeployEvent::Log(format!(
                "Copying ISO: {} -> {}",
                src_iso.display(),
                dst_iso_path.display()
            )));
            copy_file_with_progress(&src_iso, &dst_iso_path, tx)?
        } else {
            fs::metadata(&src_iso)?.len()
        }
    } else {
        let _ = tx.send(DeployEvent::Log(format!(
            "Using ISO in-place: {}",
            src_iso.display()
        )));
        fs::metadata(&src_iso)?.len()
    };
    let size_gib = ((iso_bytes as f64 / (1024.0 * 1024.0 * 1024.0)).ceil() as u64).max(1);

    // 4. Generate GRUB loopback config
    let _ = tx.send(DeployEvent::Progress {
        frac: 0.78,
        label: "Generating UEFI GRUB ISO configuration...".to_string(),
    });
    let grub_cfg = generate_iso_grub_cfg(state, iso_info);
    fs::write(install_dir.join("grub.cfg"), &grub_cfg)?;

    let efi_dir_name = state.efi_dir_name();
    let launcher_cmd = install_dir.join(format!("Launch {}.cmd", state.distro_name));

    #[cfg(windows)]
    let (boot_guid, desktop_shortcut) = {
        let grub_efi_path = resolve_iso_grub_efi(&src_iso, iso_info, &install_dir, tx)?;
        let guid = install_iso_efi_and_bcd(state, &grub_efi_path, &grub_cfg, &efi_dir_name, tx)?;
        fs::write(install_dir.join("boot-guid.txt"), &guid)?;
        fs::write(
            &launcher_cmd,
            build_launch_cmd_script(&state.distro_name, &guid),
        )?;
        let sc = if state.add_desktop_icon {
            let created =
                create_windows_desktop_shortcut(&state.distro_name, &launcher_cmd, &ico_dst)
                    .context("create Desktop shortcut")?;
            let _ = tx.send(DeployEvent::Log(format!(
                "Created Windows Desktop shortcut: {created}"
            )));
            Some(created)
        } else {
            None
        };
        (Some(guid), sc)
    };

    #[cfg(not(windows))]
    let (boot_guid, desktop_shortcut): (Option<String>, Option<String>) = {
        let _ = &efi_dir_name;
        fs::write(
            &launcher_cmd,
            build_launch_cmd_script(&state.distro_name, "{PREVIEW-GUID-0000}"),
        )?;
        let _ = tx.send(DeployEvent::Log(
            "Preview (non-Windows): skipped ESP mount, bcdedit, and Desktop .lnk creation."
                .to_string(),
        ));
        (None, None)
    };

    let meta = InstalledDistro {
        distro_id: state.distro_id.clone(),
        distro_name: state.distro_name.clone(),
        source_kind: InstallSourceKind::Iso,
        iso_path: Some(dst_iso_path.to_string_lossy().to_string()),
        mode: state.mode,
        drive_letter: state.target_drive.clone(),
        install_dir: state.install_folder.clone(),
        loop_image_path: None,
        size_gib,
        root_fs: "iso9660".to_string(),
        efi_dir: format!("\\EFI\\{efi_dir_name}"),
        boot_guid,
        icon_path: ico_dst.to_string_lossy().to_string(),
        launcher_cmd: launcher_cmd.to_string_lossy().to_string(),
        desktop_shortcut,
        secure_boot: false,
        installed_at: format_timestamp(),
    };
    fs::write(
        install_dir.join("winlux-meta.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;

    let _ = tx.send(DeployEvent::Progress {
        frac: 1.0,
        label: format!("{} ISO configured and ready!", state.distro_name),
    });
    let _ = tx.send(DeployEvent::Finished(meta));
    Ok(())
}

fn deploy_inner(
    state: &WinLuxState,
    entry: &DistroEntry,
    artifacts: &BundleArtifacts,
    tx: &Sender<DeployEvent>,
) -> Result<()> {
    let manifest = artifacts
        .manifest_info
        .as_ref()
        .context("Bundle manifest (winlux-manifest.json) missing")?;
    let rootfs_zst = artifacts
        .rootfs_zst
        .as_ref()
        .context("Bundle rootfs.img.zst missing")?;
    let grub_efi = artifacts
        .grub_efi
        .as_ref()
        .context("Bundle winlux-grubx64.efi missing")?;

    let _ = tx.send(DeployEvent::Progress {
        frac: 0.05,
        label: "Preparing installation directory...".to_string(),
    });
    let install_dir = PathBuf::from(&state.install_folder);
    fs::create_dir_all(&install_dir)
        .with_context(|| format!("create {}", install_dir.display()))?;
    let _ = tx.send(DeployEvent::Log(format!(
        "Install dir: {}",
        install_dir.display()
    )));

    // 1. Copy distro icon for Desktop shortcut
    let ico_dst = install_dir.join(format!("{}.ico", state.distro_id));
    if let Some(bundle_ico) = &artifacts.icon_ico {
        fs::copy(bundle_ico, &ico_dst)?;
    } else {
        fs::write(&ico_dst, entry.icon_ico_bytes())?;
    }
    let _ = tx.send(DeployEvent::Log(format!(
        "Saved distro icon: {}",
        ico_dst.display()
    )));

    // 2. Write install.json
    let install_json_path = install_dir.join("install.json");
    let cfg_json = serde_json::to_string_pretty(&state.to_install_config())?;
    fs::write(&install_json_path, cfg_json)?;

    // 3. Extract loop image (in LoopNtfs mode)
    let mut loop_path_opt = None;
    if state.mode == InstallMode::LoopNtfs {
        let img_path = PathBuf::from(state.loop_image_windows_path());
        let extracted = extract_zst_to_file(rootfs_zst, &img_path, tx)?;
        let target_bytes = state.size_gib * 1024 * 1024 * 1024;
        if target_bytes > extracted {
            let f = fs::OpenOptions::new().write(true).open(&img_path)?;
            f.set_len(target_bytes)?;
            let _ = tx.send(DeployEvent::Log(format!(
                "Expanded {} to {} GiB",
                img_path.display(),
                state.size_gib
            )));
        }
        loop_path_opt = Some(img_path.to_string_lossy().to_string());
    }

    // 4. Generate GRUB config
    let _ = tx.send(DeployEvent::Progress {
        frac: 0.78,
        label: "Generating UEFI GRUB configuration...".to_string(),
    });
    let grub_cfg = generate_grub_cfg(state, manifest);
    let grub_cfg_local = install_dir.join("grub.cfg");
    fs::write(&grub_cfg_local, &grub_cfg)?;

    let efi_dir_name = state.efi_dir_name();
    let launcher_cmd = install_dir.join(format!("Launch {}.cmd", state.distro_name));

    #[cfg(windows)]
    let (boot_guid, desktop_shortcut) = {
        let guid = install_efi_and_bcd(state, grub_efi, artifacts, &grub_cfg, &efi_dir_name, tx)?;
        fs::write(install_dir.join("boot-guid.txt"), &guid)?;
        fs::write(
            &launcher_cmd,
            build_launch_cmd_script(&state.distro_name, &guid),
        )?;
        let sc = if state.add_desktop_icon {
            let created =
                create_windows_desktop_shortcut(&state.distro_name, &launcher_cmd, &ico_dst)
                    .context("create Desktop shortcut")?;
            let _ = tx.send(DeployEvent::Log(format!(
                "Created Windows Desktop shortcut: {created}"
            )));
            Some(created)
        } else {
            None
        };
        (Some(guid), sc)
    };

    #[cfg(not(windows))]
    let (boot_guid, desktop_shortcut): (Option<String>, Option<String>) = {
        let _ = (grub_efi, &efi_dir_name);
        fs::write(
            &launcher_cmd,
            build_launch_cmd_script(&state.distro_name, "{PREVIEW-GUID-0000}"),
        )?;
        let _ = tx.send(DeployEvent::Log(
            "Preview (non-Windows): skipped ESP mount, bcdedit, and Desktop .lnk creation."
                .to_string(),
        ));
        (None, None)
    };

    let meta = InstalledDistro {
        distro_id: state.distro_id.clone(),
        distro_name: state.distro_name.clone(),
        source_kind: InstallSourceKind::Bundle,
        iso_path: None,
        mode: state.mode,
        drive_letter: state.target_drive.clone(),
        install_dir: state.install_folder.clone(),
        loop_image_path: loop_path_opt,
        size_gib: state.size_gib,
        root_fs: state.root_fs.clone(),
        efi_dir: format!("\\EFI\\{efi_dir_name}"),
        boot_guid,
        icon_path: ico_dst.to_string_lossy().to_string(),
        launcher_cmd: launcher_cmd.to_string_lossy().to_string(),
        desktop_shortcut,
        secure_boot: state.secure_boot,
        installed_at: format_timestamp(),
    };
    fs::write(
        install_dir.join("winlux-meta.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;

    let _ = tx.send(DeployEvent::Progress {
        frac: 1.0,
        label: format!("{} installed!", state.distro_name),
    });
    let _ = tx.send(DeployEvent::Finished(meta));
    Ok(())
}

fn format_timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

#[cfg(windows)]
fn resolve_iso_grub_efi(
    src_iso: &Path,
    iso_info: &IsoProbeInfo,
    install_dir: &Path,
    tx: &Sender<DeployEvent>,
) -> Result<PathBuf> {
    if let Some(ext) = &iso_info.external_grub_efi {
        if ext.is_file() {
            let _ = tx.send(DeployEvent::Log(format!(
                "Using NTFS-capable GRUB EFI: {}",
                ext.display()
            )));
            return Ok(ext.clone());
        }
    }

    let out_efi = install_dir.join("grubx64.efi");
    let iso_esc = src_iso.to_string_lossy().replace('\'', "''");
    let out_esc = out_efi.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $p = '{iso_esc}'\n\
         $dst = '{out_esc}'\n\
         $img = $null\n\
         try {{\n\
           $img = Mount-DiskImage -ImagePath $p -PassThru -StorageType ISO\n\
           $vol = $img | Get-Volume\n\
           $drv = $vol.DriveLetter\n\
           if (-not $drv) {{ throw 'ISO did not mount with a drive letter' }}\n\
           $root = \"$drv`:\"\n\
           if (Test-Path \"$root\\EFI\\BOOT\\grubx64.efi\") {{ Copy-Item -Force \"$root\\EFI\\BOOT\\grubx64.efi\" $dst; Write-Output 'grubx64.efi' }}\n\
           elseif (Test-Path \"$root\\EFI\\BOOT\\BOOTX64.EFI\") {{ Copy-Item -Force \"$root\\EFI\\BOOT\\BOOTX64.EFI\" $dst; Write-Output 'BOOTX64.EFI' }}\n\
           else {{ throw 'No EFI loader found inside ISO (\\EFI\\BOOT\\grubx64.efi or BOOTX64.EFI)' }}\n\
         }} finally {{\n\
           if ($img) {{ Dismount-DiskImage -ImagePath $p -ErrorAction SilentlyContinue | Out-Null }}\n\
         }}"
    );
    let copied = run_cmd(
        "powershell.exe",
        &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script],
    )
    .context("extract EFI loader from ISO (provide a standalone winlux-grubx64.efi in Step 1 if needed)")?;
    let _ = tx.send(DeployEvent::Log(format!(
        "Extracted {copied} from ISO -> {}",
        out_efi.display()
    )));
    Ok(out_efi)
}

#[cfg(windows)]
fn run_cmd(prog: &str, args: &[&str]) -> Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(prog)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .with_context(|| format!("exec {prog}"))?;
    if !out.status.success() {
        bail!(
            "{prog} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(windows)]
fn install_iso_efi_and_bcd(
    state: &WinLuxState,
    grub_efi: &Path,
    grub_cfg: &str,
    efi_dir_name: &str,
    tx: &Sender<DeployEvent>,
) -> Result<String> {
    let esp_letter = "W:";
    run_cmd("mountvol", &[esp_letter, "/s"])?;
    let efi_dst = PathBuf::from(format!("{esp_letter}\\EFI\\{efi_dir_name}"));
    let result = (|| -> Result<String> {
        fs::create_dir_all(&efi_dst)?;
        fs::write(efi_dst.join("grub.cfg"), grub_cfg)?;
        fs::copy(grub_efi, efi_dst.join("grubx64.efi"))?;
        let efi_path_rel = format!("\\EFI\\{efi_dir_name}\\grubx64.efi");
        let desc = format!("WinLux - {}", state.distro_name);
        let out = run_cmd("bcdedit", &["/copy", "{bootmgr}", "/d", &desc])?;
        let guid = out
            .split(|c| c == '{' || c == '}')
            .nth(1)
            .map(|g| format!("{{{g}}}"))
            .context("parse GUID from bcdedit")?;
        run_cmd("bcdedit", &["/set", &guid, "path", &efi_path_rel])?;
        let _ = run_cmd(
            "bcdedit",
            &["/set", "{fwbootmgr}", "displayorder", &guid, "/addlast"],
        );
        let _ = tx.send(DeployEvent::Log(format!(
            "Registered UEFI entry {guid} -> {efi_path_rel}"
        )));
        Ok(guid)
    })();
    let _ = run_cmd("mountvol", &[esp_letter, "/d"]);
    result
}

#[cfg(windows)]
fn install_efi_and_bcd(
    state: &WinLuxState,
    grub_efi: &Path,
    artifacts: &BundleArtifacts,
    grub_cfg: &str,
    efi_dir_name: &str,
    tx: &Sender<DeployEvent>,
) -> Result<String> {
    let esp_letter = "W:";
    run_cmd("mountvol", &[esp_letter, "/s"])?;
    let efi_dst = PathBuf::from(format!("{esp_letter}\\EFI\\{efi_dir_name}"));
    let result = (|| -> Result<String> {
        fs::create_dir_all(&efi_dst)?;
        fs::write(efi_dst.join("grub.cfg"), grub_cfg)?;
        let efi_path_rel = if state.secure_boot && artifacts.has_secure_boot() {
            fs::copy(
                artifacts.shim_efi.as_ref().unwrap(),
                efi_dst.join("shimx64.efi"),
            )?;
            fs::copy(
                artifacts.mm_efi.as_ref().unwrap(),
                efi_dst.join("mmx64.efi"),
            )?;
            fs::copy(grub_efi, efi_dst.join("grubx64.efi"))?;
            fs::copy(
                artifacts.vmlinuz.as_ref().unwrap(),
                efi_dst.join("vmlinuz"),
            )?;
            fs::copy(
                artifacts.initramfs.as_ref().unwrap(),
                efi_dst.join("initramfs.img"),
            )?;
            format!("\\EFI\\{efi_dir_name}\\shimx64.efi")
        } else {
            fs::copy(grub_efi, efi_dst.join("grubx64.efi"))?;
            format!("\\EFI\\{efi_dir_name}\\grubx64.efi")
        };
        let desc = format!("WinLux - {}", state.distro_name);
        let out = run_cmd("bcdedit", &["/copy", "{bootmgr}", "/d", &desc])?;
        let guid = out
            .split(|c| c == '{' || c == '}')
            .nth(1)
            .map(|g| format!("{{{g}}}"))
            .context("parse GUID from bcdedit")?;
        run_cmd("bcdedit", &["/set", &guid, "path", &efi_path_rel])?;
        let _ = run_cmd(
            "bcdedit",
            &["/set", "{fwbootmgr}", "displayorder", &guid, "/addlast"],
        );
        let _ = tx.send(DeployEvent::Log(format!(
            "Registered UEFI entry {guid} -> {efi_path_rel}"
        )));
        Ok(guid)
    })();
    let _ = run_cmd("mountvol", &[esp_letter, "/d"]);
    result
}

#[cfg(windows)]
fn create_windows_desktop_shortcut(
    distro_name: &str,
    target_cmd: &Path,
    icon_ico: &Path,
) -> Result<String> {
    let ps = format!(
        "$d = [Environment]::GetFolderPath('Desktop'); \
         $p = Join-Path $d 'Launch {name}.lnk'; \
         $ws = New-Object -ComObject WScript.Shell; \
         $sc = $ws.CreateShortcut($p); \
         $sc.TargetPath = '{target}'; \
         $sc.IconLocation = '{icon},0'; \
         $sc.WorkingDirectory = '{wd}'; \
         $sc.Save(); \
         Write-Output $p",
        name = distro_name.replace('\'', "''"),
        target = target_cmd.to_string_lossy().replace('\'', "''"),
        icon = icon_ico.to_string_lossy().replace('\'', "''"),
        wd = target_cmd
            .parent()
            .unwrap_or(Path::new("C:\\"))
            .to_string_lossy()
            .replace('\'', "''"),
    );
    run_cmd(
        "powershell.exe",
        &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps],
    )
}

pub fn launch_distro(info: &InstalledDistro) -> Result<String> {
    #[cfg(windows)]
    {
        let guid = info
            .boot_guid
            .as_deref()
            .context("No UEFI boot GUID recorded for this distro.")?;
        run_cmd("bcdedit", &["/set", "{fwbootmgr}", "bootsequence", guid])?;
        run_cmd("shutdown", &["/r", "/t", "0"])?;
        return Ok(format!("Rebooting into {}...", info.distro_name));
    }
    #[cfg(not(windows))]
    {
        Ok(format!(
            "Preview mode: on Windows this schedules one-shot reboot into {} ({}).",
            info.distro_name,
            info.boot_guid.as_deref().unwrap_or("no GUID")
        ))
    }
}

pub fn repair_desktop_shortcut(info: &InstalledDistro) -> Result<String> {
    #[cfg(windows)]
    {
        let path = create_windows_desktop_shortcut(
            &info.distro_name,
            Path::new(&info.launcher_cmd),
            Path::new(&info.icon_path),
        )?;
        return Ok(format!("Desktop icon created: {path}"));
    }
    #[cfg(not(windows))]
    {
        Ok(format!(
            "Preview mode: Desktop icon would point to {} with icon {}",
            info.launcher_cmd, info.icon_path
        ))
    }
}

pub fn uninstall_distro(info: &InstalledDistro) -> Result<String> {
    #[cfg(windows)]
    {
        if let Some(guid) = &info.boot_guid {
            let _ = run_cmd("bcdedit", &["/delete", guid, "/f"]);
        }
        let esp_letter = "W:";
        if run_cmd("mountvol", &[esp_letter, "/s"]).is_ok() {
            let efi_path = PathBuf::from(format!("{esp_letter}{}", info.efi_dir));
            let _ = fs::remove_dir_all(&efi_path);
            let _ = run_cmd("mountvol", &[esp_letter, "/d"]);
        }
        if let Some(sc) = &info.desktop_shortcut {
            let _ = fs::remove_file(sc);
        }
        let _ = fs::remove_dir_all(&info.install_dir);
        return Ok(format!("Uninstalled {}", info.distro_name));
    }
    #[cfg(not(windows))]
    {
        Ok(format!("Preview mode: would uninstall {}", info.distro_name))
    }
}

#[allow(dead_code)]
fn _keep_io_import(_: io::Error) {}

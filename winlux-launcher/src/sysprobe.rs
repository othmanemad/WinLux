use crate::model::{BundleManifest, InstalledDistro};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub letter: String,
    pub label: String,
    pub fs_type: String,
    pub total_gib: f64,
    pub free_gib: f64,
    pub uuid: Option<String>,
    pub is_system: bool,
}

impl VolumeInfo {
    pub fn display_name(&self) -> String {
        let lbl = if self.label.is_empty() {
            "Local Disk"
        } else {
            &self.label
        };
        format!(
            "{}:\\ {} ({}, {:.1} / {:.1} GiB free)",
            self.letter, lbl, self.fs_type, self.free_gib, self.total_gib
        )
    }
}

#[derive(Debug, Clone)]
pub struct PhysicalDiskInfo {
    pub number: u32,
    pub friendly_name: String,
    pub size_gib: f64,
    pub bus_type: String,
    pub is_system: bool,
}

impl PhysicalDiskInfo {
    pub fn display_name(&self) -> String {
        let tag = if self.is_system { " [WINDOWS - LOCKED]" } else { "" };
        format!(
            "Disk {}: {} — {:.1} GiB ({}){}",
            self.number, self.friendly_name, self.size_gib, self.bus_type, tag
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct BundleArtifacts {
    #[allow(dead_code)]
    pub dir: Option<PathBuf>,
    pub rootfs_zst: Option<PathBuf>,
    pub grub_efi: Option<PathBuf>,
    pub manifest: Option<PathBuf>,
    pub manifest_info: Option<BundleManifest>,
    pub icon_ico: Option<PathBuf>,
    pub shim_efi: Option<PathBuf>,
    pub mm_efi: Option<PathBuf>,
    pub mok_cer: Option<PathBuf>,
    pub vmlinuz: Option<PathBuf>,
    pub initramfs: Option<PathBuf>,
}

impl BundleArtifacts {
    pub fn is_ready(&self) -> bool {
        self.rootfs_zst.is_some() && self.grub_efi.is_some() && self.manifest_info.is_some()
    }

    pub fn has_secure_boot(&self) -> bool {
        self.shim_efi.is_some()
            && self.mm_efi.is_some()
            && self.mok_cer.is_some()
            && self.vmlinuz.is_some()
            && self.initramfs.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub is_windows: bool,
    #[allow(dead_code)]
    pub uefi_mode: bool,
    pub secure_boot_enabled: bool,
    pub fast_startup_enabled: Option<bool>,
    pub volumes: Vec<VolumeInfo>,
    pub disks: Vec<PhysicalDiskInfo>,
    pub installed: Vec<InstalledDistro>,
}

pub fn probe_bundle_dir(dir: &Path) -> BundleArtifacts {
    let mut a = BundleArtifacts {
        dir: Some(dir.to_path_buf()),
        ..Default::default()
    };
    if !dir.is_dir() {
        return a;
    }

    for name in ["rootfs.img.zst", "pengvin-os-rootfs.img.zst"] {
        let p = dir.join(name);
        if p.is_file() {
            a.rootfs_zst = Some(p);
            break;
        }
    }
    for name in ["winlux-grubx64.efi", "grubx64.efi", "pengvin-grubx64.efi"] {
        let p = dir.join(name);
        if p.is_file() {
            a.grub_efi = Some(p);
            break;
        }
    }
    for name in ["winlux-manifest.json", "manifest.json"] {
        let p = dir.join(name);
        if p.is_file() {
            if let Ok(txt) = std::fs::read_to_string(&p) {
                a.manifest_info = serde_json::from_str::<BundleManifest>(&txt).ok();
            }
            a.manifest = Some(p);
            break;
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("ico") {
                a.icon_ico = Some(p);
                break;
            }
        }
    }
    for (dst, names) in [
        (&mut a.shim_efi, &["shimx64.efi"][..]),
        (&mut a.mm_efi, &["mmx64.efi"][..]),
        (&mut a.mok_cer, &["winlux-mok.cer", "mok.cer"][..]),
        (&mut a.vmlinuz, &["vmlinuz", "winlux-vmlinuz"][..]),
        (&mut a.initramfs, &["initramfs.img", "winlux-initramfs.img"][..]),
    ] {
        for name in names {
            let p = dir.join(name);
            if p.is_file() {
                *dst = Some(p);
                break;
            }
        }
    }
    a
}

pub fn scan_installed_distros(volumes: &[VolumeInfo]) -> Vec<InstalledDistro> {
    let mut found = Vec::new();
    #[cfg(windows)]
    {
        for vol in volumes {
            let root = PathBuf::from(format!("{}:\\WinLux", vol.letter));
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let meta = entry.path().join("winlux-meta.json");
                    if meta.is_file() {
                        if let Ok(txt) = std::fs::read_to_string(&meta) {
                            if let Ok(info) = serde_json::from_str::<InstalledDistro>(&txt) {
                                found.push(info);
                            }
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = volumes;
        // Also scan WINLUX_PREVIEW_ROOT if set so devs can test dashboard UI on Linux
        if let Ok(root) = std::env::var("WINLUX_PREVIEW_ROOT") {
            let root_p = PathBuf::from(root);
            if let Ok(entries) = std::fs::read_dir(&root_p) {
                for entry in entries.flatten() {
                    let meta = entry.path().join("winlux-meta.json");
                    if meta.is_file() {
                        if let Ok(txt) = std::fs::read_to_string(&meta) {
                            if let Ok(info) = serde_json::from_str::<InstalledDistro>(&txt) {
                                found.push(info);
                            }
                        }
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.distro_name.cmp(&b.distro_name));
    found
}

pub fn probe_system() -> SystemSnapshot {
    #[cfg(windows)]
    {
        return probe_windows_system();
    }
    #[cfg(not(windows))]
    {
        let volumes = vec![
            VolumeInfo {
                letter: "C".to_string(),
                label: "Windows OS".to_string(),
                fs_type: "NTFS".to_string(),
                total_gib: 476.0,
                free_gib: 248.5,
                uuid: Some("F0125001124FCAF4".to_string()),
                is_system: true,
            },
            VolumeInfo {
                letter: "D".to_string(),
                label: "Games & Data".to_string(),
                fs_type: "NTFS".to_string(),
                total_gib: 931.5,
                free_gib: 512.0,
                uuid: Some("A1B2C3D4E5F60708".to_string()),
                is_system: false,
            },
        ];
        let disks = vec![
            PhysicalDiskInfo {
                number: 0,
                friendly_name: "NVMe SSD (Preview)".to_string(),
                size_gib: 476.9,
                bus_type: "NVMe".to_string(),
                is_system: true,
            },
            PhysicalDiskInfo {
                number: 1,
                friendly_name: "Secondary SSD (Preview)".to_string(),
                size_gib: 931.5,
                bus_type: "NVMe".to_string(),
                is_system: false,
            },
        ];
        let installed = scan_installed_distros(&volumes);
        SystemSnapshot {
            is_windows: false,
            uefi_mode: true,
            secure_boot_enabled: false,
            fast_startup_enabled: Some(false),
            volumes,
            disks,
            installed,
        }
    }
}

#[cfg(windows)]
fn run_ps(script: &str) -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(windows)]
fn probe_windows_system() -> SystemSnapshot {
    let sys_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .trim_end_matches(':')
        .to_uppercase();

    let vols_json = run_ps(
        "Get-Volume | Where-Object { $_.DriveLetter -and $_.DriveType -eq 'Fixed' } | \
         Select-Object DriveLetter,FileSystemLabel,FileSystem,Size,SizeRemaining | ConvertTo-Json -Compress",
    );
    let mut volumes = Vec::new();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&vols_json) {
        let arr = match val {
            serde_json::Value::Array(a) => a,
            other => vec![other],
        };
        for item in arr {
            let letter = item["DriveLetter"].as_str().unwrap_or("").to_uppercase();
            if letter.is_empty() {
                continue;
            }
            let total = item["Size"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0);
            let free = item["SizeRemaining"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0);
            volumes.push(VolumeInfo {
                is_system: letter == sys_drive,
                label: item["FileSystemLabel"].as_str().unwrap_or("").to_string(),
                fs_type: item["FileSystem"].as_str().unwrap_or("NTFS").to_string(),
                total_gib: total,
                free_gib: free,
                uuid: None,
                letter,
            });
        }
    }
    volumes.sort_by(|a, b| a.letter.cmp(&b.letter));

    let disks_json = run_ps(
        "Get-Disk | Select-Object Number,FriendlyName,Size,BusType,IsSystem,IsBoot | ConvertTo-Json -Compress",
    );
    let mut disks = Vec::new();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&disks_json) {
        let arr = match val {
            serde_json::Value::Array(a) => a,
            other => vec![other],
        };
        for item in arr {
            disks.push(PhysicalDiskInfo {
                number: item["Number"].as_u64().unwrap_or(0) as u32,
                friendly_name: item["FriendlyName"].as_str().unwrap_or("Disk").to_string(),
                size_gib: item["Size"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0),
                bus_type: item["BusType"].as_str().unwrap_or("").to_string(),
                is_system: item["IsSystem"].as_bool().unwrap_or(false)
                    || item["IsBoot"].as_bool().unwrap_or(false),
            });
        }
    }

    let sb = run_ps("try { if (Confirm-SecureBootUEFI) { '1' } else { '0' } } catch { '0' }") == "1";
    let fast = run_ps(
        "try { (Get-ItemProperty -Path 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Power' -Name HiberbootEnabled -ErrorAction Stop).HiberbootEnabled } catch { '' }",
    );
    let fast_startup_enabled = match fast.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    let installed = scan_installed_distros(&volumes);

    SystemSnapshot {
        is_windows: true,
        uefi_mode: true,
        secure_boot_enabled: sb,
        fast_startup_enabled,
        volumes,
        disks,
        installed,
    }
}

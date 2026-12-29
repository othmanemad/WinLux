use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallMode {
    #[serde(rename = "loop-ntfs")]
    LoopNtfs,
    #[serde(rename = "dedicated-drive")]
    DedicatedDrive,
}

impl InstallMode {
    pub fn label(self) -> &'static str {
        match self {
            InstallMode::LoopNtfs => "Wubi-Style Loop Image (inside Windows drive)",
            InstallMode::DedicatedDrive => "Dedicated Whole Drive (non-Windows SSD/USB)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WinLuxInstallConfig {
    pub version: u32,
    pub distro_id: String,
    pub distro_name: String,
    pub install: InstallSection,
    pub linux: LinuxSection,
    pub desktop_shortcut: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallSection {
    pub mode: InstallMode,
    pub size_gib: u64,
    pub root_fs: String,
    pub host_partition_uuid: Option<String>,
    pub host_fstype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_drive_letter: Option<String>,
    pub host_mountpoint: String,
    pub loop_image_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinuxSection {
    pub username: String,
    pub hostname: String,
    pub timezone: String,
    pub keymap: String,
    pub autologin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub version: u32,
    pub distro_id: String,
    pub distro_name: String,
    pub root_fs: String,
    pub root_uuid: String,
    pub uncompressed_bytes: u64,
    #[serde(default)]
    pub secure_boot: bool,
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub initramfs: String,
    #[serde(default)]
    pub efi_entry: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledDistro {
    pub distro_id: String,
    pub distro_name: String,
    pub mode: InstallMode,
    pub drive_letter: String,
    pub install_dir: String,
    pub loop_image_path: Option<String>,
    pub size_gib: u64,
    pub root_fs: String,
    pub efi_dir: String,
    pub boot_guid: Option<String>,
    pub icon_path: String,
    pub launcher_cmd: String,
    pub desktop_shortcut: Option<String>,
    pub secure_boot: bool,
    pub installed_at: String,
}

#[derive(Debug, Clone)]
pub struct WinLuxState {
    pub distro_id: String,
    pub distro_name: String,
    pub mode: InstallMode,
    pub target_drive: String,
    pub install_folder: String,
    pub size_gib: u64,
    pub root_fs: String,
    pub username: String,
    pub hostname: String,
    pub timezone: String,
    pub keymap: String,
    pub autologin: bool,
    pub add_desktop_icon: bool,
    pub secure_boot: bool,
    pub host_uuid: Option<String>,
    pub host_fstype: String,
}

impl WinLuxState {
    pub fn for_distro(id: &str, name: &str, default_hostname: &str, rec_gib: u64) -> Self {
        let safe_id = sanitize_id(id);
        Self {
            distro_id: safe_id.clone(),
            distro_name: name.to_string(),
            mode: InstallMode::LoopNtfs,
            target_drive: "C".to_string(),
            install_folder: format!("C:\\WinLux\\{safe_id}"),
            size_gib: rec_gib,
            root_fs: "ext4".to_string(),
            username: "linuxuser".to_string(),
            hostname: default_hostname.to_string(),
            timezone: "America/New_York".to_string(),
            keymap: "us".to_string(),
            autologin: false,
            add_desktop_icon: true,
            secure_boot: false,
            host_uuid: None,
            host_fstype: "ntfs3".to_string(),
        }
    }

    pub fn loop_image_windows_path(&self) -> String {
        format!(
            "{}\\{}.img",
            self.install_folder.trim_end_matches('\\'),
            self.distro_id
        )
    }

    pub fn loop_image_linux_rel_path(&self) -> String {
        let full = self.loop_image_windows_path();
        if let Some(rest) = full.get(3..) {
            format!("/{}", rest.replace('\\', "/").trim_start_matches('/'))
        } else {
            format!("/WinLux/{}/{}.img", self.distro_id, self.distro_id)
        }
    }

    pub fn efi_dir_name(&self) -> String {
        format!("WinLux-{}", self.distro_id)
    }

    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.distro_id.trim().is_empty() {
            errs.push("Distro ID cannot be empty.".to_string());
        }
        if self.distro_name.trim().is_empty() {
            errs.push("Distro name cannot be empty.".to_string());
        }
        if self.size_gib < 8 {
            errs.push("Allocated disk size must be at least 8 GiB.".to_string());
        }
        let u = self.username.trim();
        if u.is_empty() || !u.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
            || !u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        {
            errs.push("Linux username must start with a lowercase letter/underscore and contain only lowercase letters, digits, '_' or '-'.".to_string());
        }
        let h = self.hostname.trim();
        if h.is_empty() || !h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            errs.push("Hostname may contain only letters, digits, and hyphens.".to_string());
        }
        if self.root_fs != "ext4" && self.root_fs != "btrfs" {
            errs.push("Root filesystem must be ext4 or btrfs.".to_string());
        }
        if self.mode == InstallMode::LoopNtfs && self.install_folder.trim().is_empty() {
            errs.push("Install folder cannot be empty.".to_string());
        }
        errs
    }

    pub fn to_install_config(&self) -> WinLuxInstallConfig {
        WinLuxInstallConfig {
            version: 1,
            distro_id: self.distro_id.clone(),
            distro_name: self.distro_name.clone(),
            install: InstallSection {
                mode: self.mode,
                size_gib: self.size_gib,
                root_fs: self.root_fs.clone(),
                host_partition_uuid: self.host_uuid.clone(),
                host_fstype: Some(self.host_fstype.clone()),
                host_drive_letter: Some(self.target_drive.clone()),
                host_mountpoint: "/mnt/host".to_string(),
                loop_image_path: match self.mode {
                    InstallMode::LoopNtfs => Some(self.loop_image_linux_rel_path()),
                    InstallMode::DedicatedDrive => None,
                },
            },
            linux: LinuxSection {
                username: self.username.trim().to_string(),
                hostname: self.hostname.trim().to_string(),
                timezone: self.timezone.trim().to_string(),
                keymap: self.keymap.trim().to_string(),
                autologin: self.autologin,
            },
            desktop_shortcut: self.add_desktop_icon,
        }
    }
}

pub fn sanitize_id(raw: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        "custom-linux".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn generate_grub_cfg(state: &WinLuxState, manifest: &BundleManifest) -> String {
    let kernel = if manifest.kernel.is_empty() {
        "/boot/vmlinuz-linux"
    } else {
        &manifest.kernel
    };
    let initrd = if manifest.initramfs.is_empty() {
        "/boot/initramfs-linux.img"
    } else {
        &manifest.initramfs
    };
    let host_uuid = state.host_uuid.as_deref().unwrap_or("HOST_UUID_HERE");
    let loop_rel = state.loop_image_linux_rel_path();

    if state.mode == InstallMode::DedicatedDrive {
        return format!(
            "set timeout=0\n\
             set default=0\n\
             menuentry \"WinLux - {name}\" {{\n\
               search --no-floppy --fs-uuid --set=root {root_uuid}\n\
               linux {kernel} root=UUID={root_uuid} rw quiet\n\
               initrd {initrd}\n\
             }}\n",
            name = state.distro_name,
            root_uuid = manifest.root_uuid,
            kernel = kernel,
            initrd = initrd,
        );
    }

    if state.secure_boot {
        let efi_dir = state.efi_dir_name();
        return format!(
            "set timeout=0\n\
             set default=0\n\
             menuentry \"WinLux - {name} (Secure Boot)\" {{\n\
               search --no-floppy --file --set=efidev /EFI/{efi_dir}/grub.cfg\n\
               linux ($efidev)/EFI/{efi_dir}/vmlinuz winlux_host_uuid={host_uuid} winlux_loop={loop_rel} winlux_root_fs={fs} rw quiet\n\
               initrd ($efidev)/EFI/{efi_dir}/initramfs.img\n\
             }}\n",
            name = state.distro_name,
            efi_dir = efi_dir,
            host_uuid = host_uuid,
            loop_rel = loop_rel,
            fs = state.root_fs,
        );
    }

    format!(
        "set timeout=0\n\
         set default=0\n\
         menuentry \"WinLux - {name}\" {{\n\
           search --no-floppy --fs-uuid --set=host {host_uuid}\n\
           loopback loop0 ($host){loop_rel}\n\
           set root=(loop0)\n\
           linux {kernel} winlux_host_uuid={host_uuid} winlux_loop={loop_rel} winlux_root_fs={fs} rw quiet\n\
           initrd {initrd}\n\
         }}\n",
        name = state.distro_name,
        host_uuid = host_uuid,
        loop_rel = loop_rel,
        fs = state.root_fs,
        kernel = kernel,
        initrd = initrd,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_id_normalizes_names() {
        assert_eq!(sanitize_id("Ubuntu 24.04!"), "ubuntu-24-04");
        assert_eq!(sanitize_id("   "), "custom-linux");
        assert_eq!(sanitize_id("cachyos"), "cachyos");
    }

    #[test]
    fn loop_paths_convert_cleanly() {
        let mut s = WinLuxState::for_distro("ubuntu", "Ubuntu 24.04", "winlux-ubuntu", 32);
        s.install_folder = "D:\\WinLux\\ubuntu".to_string();
        assert_eq!(s.loop_image_windows_path(), "D:\\WinLux\\ubuntu\\ubuntu.img");
        assert_eq!(s.loop_image_linux_rel_path(), "/WinLux/ubuntu/ubuntu.img");
        assert_eq!(s.efi_dir_name(), "WinLux-ubuntu");
    }

    #[test]
    fn validate_catches_bad_username_and_small_disk() {
        let mut s = WinLuxState::for_distro("arch", "Arch Linux", "winlux-arch", 24);
        assert!(s.validate().is_empty());
        s.username = "BadUser".to_string();
        s.size_gib = 4;
        let errs = s.validate();
        assert_eq!(errs.len(), 2);
    }

    #[test]
    fn grub_cfg_generates_loop_and_secure_boot_entries() {
        let mut s = WinLuxState::for_distro("cachyos", "CachyOS", "winlux-cachyos", 32);
        s.host_uuid = Some("AABBCCDD11223344".to_string());
        let m = BundleManifest {
            version: 1,
            distro_id: "cachyos".to_string(),
            distro_name: "CachyOS".to_string(),
            root_fs: "ext4".to_string(),
            root_uuid: "12345678-1234-1234-1234-1234567890ab".to_string(),
            uncompressed_bytes: 1_000_000,
            secure_boot: false,
            kernel: "/boot/vmlinuz-linux-cachyos".to_string(),
            initramfs: "/boot/initramfs-linux-cachyos.img".to_string(),
            efi_entry: String::new(),
        };
        let unsigned = generate_grub_cfg(&s, &m);
        assert!(unsigned.contains("loopback loop0 ($host)/WinLux/cachyos/cachyos.img"));
        assert!(unsigned.contains("winlux_host_uuid=AABBCCDD11223344"));

        s.secure_boot = true;
        let signed = generate_grub_cfg(&s, &m);
        assert!(signed.contains("/EFI/WinLux-cachyos/vmlinuz"));
        assert!(signed.contains("/EFI/WinLux-cachyos/initramfs.img"));
    }

    #[test]
    fn install_config_serializes_clean_json() {
        let s = WinLuxState::for_distro("fedora", "Fedora Workstation", "winlux-fedora", 32);
        let json = serde_json::to_string_pretty(&s.to_install_config()).unwrap();
        assert!(json.contains("\"distro_id\": \"fedora\""));
        assert!(json.contains("\"desktop_shortcut\": true"));
    }
}

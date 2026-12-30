use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const EMBEDDED_CATALOG: &str = include_str!("../../catalog/distros.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistroEntry {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub family: String,
    pub desktop: String,
    pub accent_rgb: [u8; 3],
    pub min_gib: u64,
    pub recommended_gib: u64,
    pub icon_file: String,
    pub default_hostname: String,
    pub secure_boot_supported: bool,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub notes: String,
}

impl DistroEntry {
    pub fn icon_png_bytes(&self) -> &'static [u8] {
        match self.id.as_str() {
            "cachyos" => include_bytes!("../../assets/icons/cachyos.png"),
            "ubuntu" => include_bytes!("../../assets/icons/ubuntu.png"),
            "fedora" => include_bytes!("../../assets/icons/fedora.png"),
            "nobara" => include_bytes!("../../assets/icons/nobara.png"),
            "bazzite" => include_bytes!("../../assets/icons/bazzite.png"),
            "arch" => include_bytes!("../../assets/icons/arch.png"),
            "debian" => include_bytes!("../../assets/icons/debian.png"),
            "mint" => include_bytes!("../../assets/icons/mint.png"),
            _ => include_bytes!("../../assets/icons/custom.png"),
        }
    }

    pub fn icon_ico_bytes(&self) -> &'static [u8] {
        match self.id.as_str() {
            "cachyos" => include_bytes!("../../assets/icons/cachyos.ico"),
            "ubuntu" => include_bytes!("../../assets/icons/ubuntu.ico"),
            "fedora" => include_bytes!("../../assets/icons/fedora.ico"),
            "nobara" => include_bytes!("../../assets/icons/nobara.ico"),
            "bazzite" => include_bytes!("../../assets/icons/bazzite.ico"),
            "arch" => include_bytes!("../../assets/icons/arch.ico"),
            "debian" => include_bytes!("../../assets/icons/debian.ico"),
            "mint" => include_bytes!("../../assets/icons/mint.ico"),
            _ => include_bytes!("../../assets/icons/custom.ico"),
        }
    }
}

pub fn winlux_logo_png_bytes() -> &'static [u8] {
    include_bytes!("../../assets/icons/winlux.png")
}

pub fn load_catalog() -> Vec<DistroEntry> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("catalog").join("distros.json"));
            candidates.push(dir.join("..").join("catalog").join("distros.json"));
        }
    }
    candidates.push(PathBuf::from("catalog/distros.json"));
    candidates.push(PathBuf::from("../catalog/distros.json"));

    for p in candidates {
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(list) = serde_json::from_str::<Vec<DistroEntry>>(&text) {
                if !list.is_empty() {
                    return list;
                }
            }
        }
    }

    serde_json::from_str(EMBEDDED_CATALOG).unwrap_or_default()
}

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;

#[cfg(windows)]
const GITHUB_RELEASES_TAG_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/tags";

#[derive(Debug, Clone)]
pub enum BundleDlEvent {
    Progress { frac: f32, label: String },
    Finished { dir: PathBuf },
    Failed(String),
}

pub fn official_bundle_tag(distro_id: &str) -> Option<&'static str> {
    match distro_id.trim().to_ascii_lowercase().as_str() {
        "cachyos" => Some("bundle-cachyos"),
        "ubuntu" => Some("bundle-ubuntu"),
        "fedora" => Some("bundle-fedora"),
        "nobara" => Some("bundle-nobara"),
        "bazzite" => Some("bundle-bazzite"),
        _ => None,
    }
}

pub fn collect_sorted_rootfs_parts(asset_names: &[String]) -> Vec<String> {
    let mut parts: Vec<String> = asset_names
        .iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            lower.starts_with("rootfs.img.zst.part")
        })
        .cloned()
        .collect();
    parts.sort();
    parts
}

pub fn start_official_bundle_download(
    distro_id: String,
    dest_dir: PathBuf,
    tx: Sender<BundleDlEvent>,
) {
    thread::spawn(move || {
        #[cfg(windows)]
        {
            if let Err(err) = download_bundle_windows(&distro_id, &dest_dir, &tx) {
                let _ = tx.send(BundleDlEvent::Failed(format!("{err:#}")));
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&distro_id, &dest_dir);
            let _ = tx.send(BundleDlEvent::Failed(
                "Official bundle download is available on Windows live builds.".to_string(),
            ));
        }
    });
}

#[cfg(windows)]
fn run_ps(script: &str) -> anyhow::Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| anyhow::anyhow!("Failed to run PowerShell downloader: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        anyhow::bail!(
            "{}",
            if detail.is_empty() {
                "PowerShell download failed".to_string()
            } else {
                detail
            }
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(windows)]
fn file_sha256_lower(path: &std::path::Path) -> anyhow::Result<String> {
    let escaped = path.to_string_lossy().replace('\'', "''");
    let hash = run_ps(&format!(
        "(Get-FileHash -Algorithm SHA256 -Path '{escaped}').Hash.ToLower()"
    ))?;
    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        anyhow::bail!("Could not compute valid SHA-256 hash for {}", path.display());
    }
    Ok(hash)
}

#[cfg(windows)]
fn download_asset(url: &str, out_path: &std::path::Path) -> anyhow::Result<()> {
    let escaped_url = url.replace('\'', "''");
    let escaped_out = out_path.to_string_lossy().replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         Invoke-WebRequest -Uri '{escaped_url}' -OutFile '{escaped_out}' -Headers @{{ 'User-Agent' = 'WinLux-BundleDownloader' }} -UseBasicParsing -TimeoutSec 1800"
    ))?;
    Ok(())
}

#[cfg(windows)]
fn verify_if_listed(
    sums_text: &str,
    asset_name: &str,
    path: &std::path::Path,
) -> anyhow::Result<()> {
    if let Some(expected) = crate::updater::parse_sha256_for_asset(sums_text, asset_name) {
        let actual = file_sha256_lower(path)?;
        if actual != expected {
            let _ = std::fs::remove_file(path);
            anyhow::bail!(
                "SHA-256 mismatch for {asset_name}! Expected {}, got {}.",
                &expected[..12],
                &actual[..12]
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn download_bundle_windows(
    distro_id: &str,
    dest_dir: &PathBuf,
    tx: &Sender<BundleDlEvent>,
) -> anyhow::Result<()> {
    let tag = official_bundle_tag(distro_id).ok_or_else(|| {
        anyhow::anyhow!("No official persistent bundle is configured for '{distro_id}'.")
    })?;

    let _ = tx.send(BundleDlEvent::Progress {
        frac: 0.04,
        label: format!("Checking official bundle release ({tag})..."),
    });

    let api_url = format!("{GITHUB_RELEASES_TAG_API}/{tag}");
    let meta_json = match run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $rel = Invoke-RestMethod -Uri '{api_url}' -Headers @{{ 'User-Agent' = 'WinLux-BundleDownloader'; 'Accept' = 'application/vnd.github+json' }} -TimeoutSec 30\n\
         $assets = @($rel.assets | ForEach-Object {{ [PSCustomObject]@{{ name = [string]$_.name; url = [string]$_.browser_download_url; size = [int64]$_.size }} }})\n\
         ConvertTo-Json -InputObject $assets -Compress"
    )) {
        Ok(s) => s,
        Err(_) => anyhow::bail!(
            "Official bundle for {distro_id} ({tag}) is not published yet. Trigger 'Build Persistent Bundles' on GitHub Actions or use an ISO / local bundle."
        ),
    };

    let raw_val: serde_json::Value = serde_json::from_str(&meta_json)
        .map_err(|e| anyhow::anyhow!("Invalid release assets JSON: {e}"))?;
    let assets_arr = match raw_val {
        serde_json::Value::Array(a) => a,
        other => vec![other],
    };

    let mut url_map = std::collections::HashMap::<String, String>::new();
    let mut names = Vec::new();
    for item in &assets_arr {
        if let (Some(n), Some(u)) = (item["name"].as_str(), item["url"].as_str()) {
            names.push(n.to_string());
            url_map.insert(n.to_string(), u.to_string());
        }
    }

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| anyhow::anyhow!("Create bundle dir {}: {e}", dest_dir.display()))?;

    let mut sums_text = String::new();
    if let Some(sums_url) = url_map.get("SHA256SUMS.txt") {
        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.08,
            label: "Fetching SHA256SUMS.txt...".to_string(),
        });
        let sums_path = dest_dir.join("SHA256SUMS.txt");
        download_asset(sums_url, &sums_path)?;
        sums_text = std::fs::read_to_string(&sums_path).unwrap_or_default();
    }

    for required in ["winlux-manifest.json", "winlux-grubx64.efi"] {
        let url = url_map
            .get(required)
            .ok_or_else(|| anyhow::anyhow!("Release '{tag}' is missing {required}."))?;
        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.14,
            label: format!("Downloading {required}..."),
        });
        let out_path = dest_dir.join(required);
        download_asset(url, &out_path)?;
        verify_if_listed(&sums_text, required, &out_path)?;
    }

    let parts = collect_sorted_rootfs_parts(&names);
    let final_rootfs = dest_dir.join("rootfs.img.zst");

    if let Some(single_url) = url_map.get("rootfs.img.zst") {
        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.25,
            label: "Downloading rootfs.img.zst (this may take a few minutes)...".to_string(),
        });
        download_asset(single_url, &final_rootfs)?;
        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.92,
            label: "Verifying rootfs.img.zst SHA-256...".to_string(),
        });
        verify_if_listed(&sums_text, "rootfs.img.zst", &final_rootfs)?;
    } else if !parts.is_empty() {
        let total_parts = parts.len().max(1);
        let mut part_paths = Vec::with_capacity(total_parts);
        for (idx, part_name) in parts.iter().enumerate() {
            let url = url_map
                .get(part_name)
                .ok_or_else(|| anyhow::anyhow!("Missing URL for {part_name}"))?;
            let frac = 0.20 + (idx as f32 / total_parts as f32) * 0.65;
            let _ = tx.send(BundleDlEvent::Progress {
                frac,
                label: format!("Downloading {part_name} ({}/{total_parts})...", idx + 1),
            });
            let p_path = dest_dir.join(part_name);
            download_asset(url, &p_path)?;
            verify_if_listed(&sums_text, part_name, &p_path)?;
            part_paths.push(p_path);
        }

        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.88,
            label: "Reassembling rootfs.img.zst from parts...".to_string(),
        });
        {
            use std::io::Write;
            let mut out = std::fs::File::create(&final_rootfs)?;
            for p_path in &part_paths {
                let mut f = std::fs::File::open(p_path)?;
                std::io::copy(&mut f, &mut out)?;
            }
            out.flush()?;
        }
        for p_path in &part_paths {
            let _ = std::fs::remove_file(p_path);
        }
        let _ = tx.send(BundleDlEvent::Progress {
            frac: 0.95,
            label: "Verifying combined rootfs.img.zst SHA-256...".to_string(),
        });
        verify_if_listed(&sums_text, "rootfs.img.zst", &final_rootfs)?;
    } else {
        anyhow::bail!("Release '{tag}' does not contain rootfs.img.zst or split parts.");
    }

    let _ = tx.send(BundleDlEvent::Progress {
        frac: 1.0,
        label: format!("{distro_id} persistent bundle ready!"),
    });
    let _ = tx.send(BundleDlEvent::Finished {
        dir: dest_dir.clone(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_bundle_tag_maps_all_five_distros() {
        assert_eq!(official_bundle_tag("cachyos"), Some("bundle-cachyos"));
        assert_eq!(official_bundle_tag("ubuntu"), Some("bundle-ubuntu"));
        assert_eq!(official_bundle_tag("fedora"), Some("bundle-fedora"));
        assert_eq!(official_bundle_tag("nobara"), Some("bundle-nobara"));
        assert_eq!(official_bundle_tag("bazzite"), Some("bundle-bazzite"));
        assert_eq!(official_bundle_tag("arch"), None);
        assert_eq!(official_bundle_tag("custom"), None);
    }

    #[test]
    fn collect_sorted_rootfs_parts_sorts_cleanly() {
        let input = vec![
            "winlux-manifest.json".to_string(),
            "rootfs.img.zst.part02".to_string(),
            "SHA256SUMS.txt".to_string(),
            "rootfs.img.zst.part00".to_string(),
            "rootfs.img.zst.part01".to_string(),
        ];
        assert_eq!(
            collect_sorted_rootfs_parts(&input),
            vec![
                "rootfs.img.zst.part00",
                "rootfs.img.zst.part01",
                "rootfs.img.zst.part02",
            ]
        );
    }
}

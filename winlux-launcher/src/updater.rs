use std::sync::mpsc::Sender;
use std::thread;

#[cfg(windows)]
const LATEST_MAIN_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/tags/latest-main";
#[cfg(windows)]
const LATEST_STABLE_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/latest";

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Status(String),
    Available { tag: String },
    UpToDate(String),
    Relaunching(String),
    Failed(String),
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.is_file() {
            let _ = std::fs::remove_file(old);
        }
        let leftover_new = exe.with_extension("exe.new");
        if leftover_new.is_file() {
            let _ = std::fs::remove_file(leftover_new);
        }
    }
}

pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?;
        let cleaned_name = name.trim_start_matches('*').to_ascii_lowercase();
        if hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
            && cleaned_name == target
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn start_update_check(tx: Sender<UpdateEvent>) {
    thread::spawn(move || {
        #[cfg(windows)]
        {
            if let Err(err) = run_windows_update_check(&tx) {
                let _ = tx.send(UpdateEvent::Failed(format!("{err:#}")));
            }
        }
        #[cfg(not(windows))]
        {
            let _ = tx;
        }
    });
}

pub fn start_manual_update(tx: Sender<UpdateEvent>) {
    thread::spawn(move || {
        #[cfg(windows)]
        {
            if let Err(err) = run_windows_update(&tx) {
                let _ = tx.send(UpdateEvent::Failed(format!("{err:#}")));
            }
        }
        #[cfg(not(windows))]
        {
            let _ = tx.send(UpdateEvent::Failed(
                "Self-update is only supported on Windows builds.".to_string(),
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
        .map_err(|e| anyhow::anyhow!("Failed to run PowerShell updater: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        anyhow::bail!(
            "{}",
            if detail.is_empty() {
                "PowerShell updater failed".to_string()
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
fn fetch_latest_release_meta() -> anyhow::Result<(String, String, String)> {
    let meta_script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $headers = @{{ 'User-Agent' = 'WinLux-Updater'; 'Accept' = 'application/vnd.github+json' }}\n\
         $rel = $null\n\
         try {{\n\
           $rel = Invoke-RestMethod -Uri '{LATEST_MAIN_API}' -Headers $headers -TimeoutSec 20\n\
         }} catch {{\n\
           $rel = Invoke-RestMethod -Uri '{LATEST_STABLE_API}' -Headers $headers -TimeoutSec 20\n\
         }}\n\
         $exe = $rel.assets | Where-Object {{ $_.name -eq 'WinLux.exe' }} | Select-Object -First 1\n\
         $sums = $rel.assets | Where-Object {{ $_.name -eq 'SHA256SUMS.txt' }} | Select-Object -First 1\n\
         [PSCustomObject]@{{\n\
           tag = [string]$rel.tag_name\n\
           name = [string]$rel.name\n\
           exeUrl = if ($exe) {{ [string]$exe.browser_download_url }} else {{ '' }}\n\
           sumsUrl = if ($sums) {{ [string]$sums.browser_download_url }} else {{ '' }}\n\
         }} | ConvertTo-Json -Compress"
    );

    let meta_json = run_ps(&meta_script)?;
    let meta: serde_json::Value = serde_json::from_str(&meta_json)
        .map_err(|e| anyhow::anyhow!("Invalid release metadata JSON: {e}"))?;

    let tag = meta["tag"].as_str().unwrap_or("latest").to_string();
    let exe_url = meta["exeUrl"].as_str().unwrap_or("").to_string();
    let sums_url = meta["sumsUrl"].as_str().unwrap_or("").to_string();
    if exe_url.is_empty() {
        anyhow::bail!("Release '{tag}' does not contain WinLux.exe.");
    }
    Ok((tag, exe_url, sums_url))
}

#[cfg(windows)]
fn fetch_expected_exe_hash(sums_url: &str) -> anyhow::Result<Option<String>> {
    if sums_url.is_empty() {
        return Ok(None);
    }
    let escaped_sums_url = sums_url.replace('\'', "''");
    let sums_text = run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $r = Invoke-WebRequest -Uri '{escaped_sums_url}' -Headers @{{ 'User-Agent' = 'WinLux-Updater' }} -UseBasicParsing -TimeoutSec 20\n\
         $r.Content"
    ))?;
    Ok(parse_sha256_for_asset(&sums_text, "WinLux.exe"))
}

#[cfg(windows)]
fn run_windows_update_check(tx: &Sender<UpdateEvent>) -> anyhow::Result<()> {
    let (tag, _exe_url, sums_url) = fetch_latest_release_meta()?;
    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let current_hash = file_sha256_lower(&current_exe)?;
    let expected_hash = fetch_expected_exe_hash(&sums_url)?;
    match expected_hash {
        Some(ref exp) if exp == &current_hash => {
            let _ = tx.send(UpdateEvent::UpToDate(format!(
                "WinLux is up to date ({tag})."
            )));
        }
        Some(_) => {
            let _ = tx.send(UpdateEvent::Available { tag });
        }
        None => {
            let _ = tx.send(UpdateEvent::UpToDate(format!(
                "No checksum published for {tag}; skipping update indicator."
            )));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn run_windows_update(tx: &Sender<UpdateEvent>) -> anyhow::Result<()> {
    let _ = tx.send(UpdateEvent::Status(
        "Checking latest GitHub build...".to_string(),
    ));

    let (tag, exe_url, sums_url) = fetch_latest_release_meta()?;

    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let current_hash = file_sha256_lower(&current_exe)?;
    let expected_hash = fetch_expected_exe_hash(&sums_url)?;

    if let Some(ref exp) = expected_hash {
        if exp == &current_hash {
            let short = &current_hash[..8];
            let _ = tx.send(UpdateEvent::UpToDate(format!(
                "Already on latest ({tag}, sha256 {short}...)."
            )));
            return Ok(());
        }
    }

    let _ = tx.send(UpdateEvent::Status(format!(
        "Downloading {tag} WinLux.exe..."
    )));

    let new_exe = current_exe.with_extension("exe.new");
    let old_exe = current_exe.with_extension("exe.old");
    if new_exe.is_file() {
        let _ = std::fs::remove_file(&new_exe);
    }

    let escaped_exe_url = exe_url.replace('\'', "''");
    let escaped_new = new_exe.to_string_lossy().replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         Invoke-WebRequest -Uri '{escaped_exe_url}' -OutFile '{escaped_new}' -Headers @{{ 'User-Agent' = 'WinLux-Updater' }} -UseBasicParsing -TimeoutSec 120"
    ))?;

    let _ = tx.send(UpdateEvent::Status("Verifying SHA-256...".to_string()));
    let new_hash = file_sha256_lower(&new_exe)?;
    if let Some(ref exp) = expected_hash {
        if &new_hash != exp {
            let _ = std::fs::remove_file(&new_exe);
            anyhow::bail!(
                "SHA-256 mismatch! Expected {}, got {}. Update aborted.",
                &exp[..12],
                &new_hash[..12]
            );
        }
    }
    if new_hash == current_hash {
        let _ = std::fs::remove_file(&new_exe);
        let short = &current_hash[..8];
        let _ = tx.send(UpdateEvent::UpToDate(format!(
            "Already on latest ({tag}, sha256 {short}...)."
        )));
        return Ok(());
    }

    let _ = tx.send(UpdateEvent::Status("Applying update...".to_string()));
    if old_exe.is_file() {
        let _ = std::fs::remove_file(&old_exe);
    }
    std::fs::rename(&current_exe, &old_exe)
        .map_err(|e| anyhow::anyhow!("Failed to stage current executable: {e}"))?;
    if let Err(e) = std::fs::rename(&new_exe, &current_exe) {
        let _ = std::fs::rename(&old_exe, &current_exe);
        anyhow::bail!("Failed to install new executable: {e}");
    }

    let _ = tx.send(UpdateEvent::Relaunching(format!(
        "Updated to {tag}! Relaunching..."
    )));
    std::process::Command::new(&current_exe)
        .spawn()
        .map_err(|e| anyhow::anyhow!("Updated, but failed to relaunch automatically: {e}"))?;

    // Give UI one brief moment to render status before exit.
    thread::sleep(std::time::Duration::from_millis(350));
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_sha256_finds_matching_asset() {
        let sums = "73E8D672A86D764107BF4384924311D8A5FCF14D249EF36EEFE475657A427913  WinLux.exe\n\
                    c3a1034b7178b5762afd19978c3a0d00e40c7fb06959fd505322ce2a2cfa197e  *WinLux-v0.7.0-win64.zip\n";
        assert_eq!(
            parse_sha256_for_asset(sums, "winlux.exe"),
            Some("73e8d672a86d764107bf4384924311d8a5fcf14d249ef36eefe475657a427913".to_string())
        );
        assert_eq!(
            parse_sha256_for_asset(sums, "WinLux-v0.7.0-win64.zip"),
            Some("c3a1034b7178b5762afd19978c3a0d00e40c7fb06959fd505322ce2a2cfa197e".to_string())
        );
        assert_eq!(parse_sha256_for_asset(sums, "missing.exe"), None);
    }

    #[test]
    fn parse_sha256_rejects_malformed_lines() {
        let sums = "notahash WinLux.exe\n1234  WinLux.exe\n\n";
        assert_eq!(parse_sha256_for_asset(sums, "WinLux.exe"), None);
    }
}

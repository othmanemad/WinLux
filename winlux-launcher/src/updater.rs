use std::sync::mpsc::Sender;
use std::thread;

#[cfg(windows)]
const LATEST_MAIN_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/tags/latest-main";
#[cfg(windows)]
const LATEST_STABLE_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/latest";

#[cfg(windows)]
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const CURRENT_GIT_SHA: &str = env!("WINLUX_GIT_SHA");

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

pub fn normalize_digest_hex(digest: &str) -> Option<String> {
    let trimmed = digest.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

pub fn parse_semver(tag_or_ver: &str) -> Option<(u64, u64, u64)> {
    let s = tag_or_ver
        .trim()
        .trim_start_matches(['v', 'V']);
    let mut parts = s.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch_raw = parts.next().unwrap_or("0");
    let patch_digits: String = patch_raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    let patch = if patch_digits.is_empty() {
        0
    } else {
        patch_digits.parse::<u64>().ok()?
    };
    Some((major, minor, patch))
}

pub fn is_remote_newer(
    cur_ver: &str,
    cur_sha: &str,
    cur_hash: &str,
    remote_ver: Option<&str>,
    remote_sha: Option<&str>,
    remote_hash: Option<&str>,
) -> bool {
    if let Some(rh) = remote_hash {
        if rh.eq_ignore_ascii_case(cur_hash) {
            return false;
        }
    }
    let cur_sem = parse_semver(cur_ver);
    let rem_sem = remote_ver.and_then(parse_semver);
    if let (Some(cs), Some(rs)) = (cur_sem, rem_sem) {
        if rs > cs {
            return true;
        }
        if rs < cs {
            return false;
        }
        // Same version: only treat as newer if remote commit SHA differs from ours.
        if let Some(rsha) = remote_sha {
            let rsha = rsha.trim();
            if !rsha.is_empty() {
                return !rsha.eq_ignore_ascii_case(cur_sha.trim());
            }
        }
        return false;
    }
    if let Some(rsha) = remote_sha {
        let rsha = rsha.trim();
        if !rsha.is_empty() {
            return !rsha.eq_ignore_ascii_case(cur_sha.trim());
        }
    }
    false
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
struct ReleaseCandidate {
    tag: String,
    version: Option<String>,
    commit: Option<String>,
    exe_url: String,
    exe_hash: Option<String>,
    sums_url: String,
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
fn fetch_url_utf8(url: &str) -> anyhow::Result<String> {
    let escaped = url.replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $r = Invoke-WebRequest -Uri '{escaped}' -Headers @{{ 'User-Agent' = 'WinLux-Updater' }} -UseBasicParsing -TimeoutSec 20\n\
         if ($r.Content -is [byte[]]) {{ [System.Text.Encoding]::UTF8.GetString($r.Content) }} else {{ [string]$r.Content }}"
    ))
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
fn fetch_release_candidate(api_url: &str) -> Option<ReleaseCandidate> {
    let escaped = api_url.replace('\'', "''");
    let meta_json = run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $headers = @{{ 'User-Agent' = 'WinLux-Updater'; 'Accept' = 'application/vnd.github+json' }}\n\
         $rel = Invoke-RestMethod -Uri '{escaped}' -Headers $headers -TimeoutSec 20\n\
         $exe = $rel.assets | Where-Object {{ $_.name -eq 'WinLux.exe' }} | Select-Object -First 1\n\
         $sums = $rel.assets | Where-Object {{ $_.name -eq 'SHA256SUMS.txt' }} | Select-Object -First 1\n\
         $info = $rel.assets | Where-Object {{ $_.name -eq 'BUILD_INFO.json' }} | Select-Object -First 1\n\
         [PSCustomObject]@{{\n\
           tag = [string]$rel.tag_name\n\
           exeUrl = if ($exe) {{ [string]$exe.browser_download_url }} else {{ '' }}\n\
           exeDigest = if ($exe -and $exe.digest) {{ [string]$exe.digest }} else {{ '' }}\n\
           sumsUrl = if ($sums) {{ [string]$sums.browser_download_url }} else {{ '' }}\n\
           infoUrl = if ($info) {{ [string]$info.browser_download_url }} else {{ '' }}\n\
         }} | ConvertTo-Json -Compress"
    ))
    .ok()?;

    let meta: serde_json::Value = serde_json::from_str(&meta_json).ok()?;
    let tag = meta["tag"].as_str().unwrap_or("").trim().to_string();
    let exe_url = meta["exeUrl"].as_str().unwrap_or("").trim().to_string();
    if tag.is_empty() || exe_url.is_empty() {
        return None;
    }
    let sums_url = meta["sumsUrl"].as_str().unwrap_or("").trim().to_string();
    let info_url = meta["infoUrl"].as_str().unwrap_or("").trim().to_string();
    let mut exe_hash = meta["exeDigest"]
        .as_str()
        .and_then(normalize_digest_hex);

    let mut version = parse_semver(&tag).map(|(a, b, c)| format!("{a}.{b}.{c}"));
    let mut commit = None;

    if !info_url.is_empty() {
        if let Ok(info_txt) = fetch_url_utf8(&info_url) {
            if let Ok(info_val) = serde_json::from_str::<serde_json::Value>(&info_txt) {
                if let Some(v) = info_val["version"].as_str().map(str::trim) {
                    if !v.is_empty() {
                        version = Some(v.to_string());
                    }
                }
                if let Some(c) = info_val["commit"].as_str().map(str::trim) {
                    if !c.is_empty() {
                        commit = Some(c.to_string());
                    }
                }
            }
        }
    }

    if exe_hash.is_none() && !sums_url.is_empty() {
        if let Ok(sums_text) = fetch_url_utf8(&sums_url) {
            exe_hash = parse_sha256_for_asset(&sums_text, "WinLux.exe");
        }
    }

    Some(ReleaseCandidate {
        tag,
        version,
        commit,
        exe_url,
        exe_hash,
        sums_url,
    })
}

#[cfg(windows)]
fn fetch_best_release_candidate() -> anyhow::Result<ReleaseCandidate> {
    let stable = fetch_release_candidate(LATEST_STABLE_API);
    let rolling = fetch_release_candidate(LATEST_MAIN_API);

    match (stable, rolling) {
        (Some(s), Some(r)) => {
            let s_sem = s.version.as_deref().and_then(parse_semver);
            let r_sem = r.version.as_deref().and_then(parse_semver);
            match (s_sem, r_sem) {
                (Some(ss), Some(rs)) if ss > rs => Ok(s),
                (Some(_), None) => Ok(s),
                _ => Ok(r),
            }
        }
        (Some(s), None) => Ok(s),
        (None, Some(r)) => Ok(r),
        (None, None) => anyhow::bail!("Could not reach GitHub Releases API for WinLux updates."),
    }
}

#[cfg(windows)]
fn display_tag_for(c: &ReleaseCandidate) -> String {
    if c.tag == "latest-main" {
        if let Some(ref ver) = c.version {
            if let Some(ref sha) = c.commit {
                return format!("v{ver} • {sha}");
            }
            return format!("v{ver}");
        }
        if let Some(ref sha) = c.commit {
            return format!("main • {sha}");
        }
    }
    c.tag.clone()
}

#[cfg(windows)]
fn run_windows_update_check(tx: &Sender<UpdateEvent>) -> anyhow::Result<()> {
    let cand = fetch_best_release_candidate()?;
    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let current_hash = file_sha256_lower(&current_exe)?;
    let label = display_tag_for(&cand);

    if is_remote_newer(
        CURRENT_VERSION,
        CURRENT_GIT_SHA,
        &current_hash,
        cand.version.as_deref(),
        cand.commit.as_deref(),
        cand.exe_hash.as_deref(),
    ) {
        let _ = tx.send(UpdateEvent::Available { tag: label });
    } else {
        let _ = tx.send(UpdateEvent::UpToDate(format!(
            "WinLux is up to date ({label})."
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn run_windows_update(tx: &Sender<UpdateEvent>) -> anyhow::Result<()> {
    let _ = tx.send(UpdateEvent::Status(
        "Checking latest GitHub build...".to_string(),
    ));

    let cand = fetch_best_release_candidate()?;
    let label = display_tag_for(&cand);
    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let current_hash = file_sha256_lower(&current_exe)?;

    let mut expected_hash = cand.exe_hash.clone();
    if expected_hash.is_none() && !cand.sums_url.is_empty() {
        if let Ok(sums_text) = fetch_url_utf8(&cand.sums_url) {
            expected_hash = parse_sha256_for_asset(&sums_text, "WinLux.exe");
        }
    }

    if !is_remote_newer(
        CURRENT_VERSION,
        CURRENT_GIT_SHA,
        &current_hash,
        cand.version.as_deref(),
        cand.commit.as_deref(),
        expected_hash.as_deref(),
    ) {
        let _ = tx.send(UpdateEvent::UpToDate(format!(
            "Already on latest ({label})."
        )));
        return Ok(());
    }

    let _ = tx.send(UpdateEvent::Status(format!(
        "Downloading {label} WinLux.exe..."
    )));

    let new_exe = current_exe.with_extension("exe.new");
    let old_exe = current_exe.with_extension("exe.old");
    if new_exe.is_file() {
        let _ = std::fs::remove_file(&new_exe);
    }

    let escaped_exe_url = cand.exe_url.replace('\'', "''");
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
        "Updated to {label}! Relaunching..."
    )));
    if std::process::Command::new(&current_exe).spawn().is_err() {
        let escaped_cur = current_exe.to_string_lossy().replace('\'', "''");
        let _ = run_ps(&format!("Start-Process -FilePath '{escaped_cur}'"));
    }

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

    #[test]
    fn normalize_digest_handles_github_format() {
        let h = "87b2db82f22fbd30a3a90e6e67e9defe554ce73a1ceac7389022550760c96c4b";
        assert_eq!(
            normalize_digest_hex(&format!("sha256:{h}")),
            Some(h.to_string())
        );
        assert_eq!(normalize_digest_hex("sha256:bad"), None);
    }

    #[test]
    fn parse_semver_and_is_remote_newer_prevent_downgrades() {
        assert_eq!(parse_semver("v0.9.0"), Some((0, 9, 0)));
        assert_eq!(parse_semver("0.10.2"), Some((0, 10, 2)));
        assert_eq!(parse_semver("latest-main"), None);

        // Newer version -> update available
        assert!(is_remote_newer(
            "0.8.0", "aaaaaaa", "h1", Some("0.9.0"), Some("bbbbbbb"), Some("h2")
        ));
        // Older stale rolling build -> never downgrade
        assert!(!is_remote_newer(
            "0.9.0", "bbbbbbb", "h1", Some("0.8.0"), Some("aaaaaaa"), Some("h2")
        ));
        // Same version + same commit (local vs CI hash diff) -> already up to date
        assert!(!is_remote_newer(
            "0.9.0", "7b7b943", "localhash", Some("0.9.0"), Some("7b7b943"), Some("cihash")
        ));
        // Same version + newer rolling commit -> update available
        assert!(is_remote_newer(
            "0.9.0", "7b7b943", "h1", Some("0.9.0"), Some("9999999"), Some("h2")
        ));
        // Exact same SHA-256 -> never update
        assert!(!is_remote_newer(
            "0.8.0", "aaaaaaa", "samehash", Some("0.9.0"), Some("bbbbbbb"), Some("samehash")
        ));
    }
}

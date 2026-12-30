use std::sync::mpsc::Sender;
use std::thread;

#[cfg(windows)]
const GITHUB_REPO: &str = "pittyright-sudo/WinLux";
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
    let s = tag_or_ver.trim().trim_start_matches(['v', 'V']);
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
        if !cur_hash.is_empty() && rh.eq_ignore_ascii_case(cur_hash) {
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
#[derive(Debug, Clone)]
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
         $req = [System.Net.HttpWebRequest]::Create('{escaped}')\n\
         $req.Method = 'GET'\n\
         $req.UserAgent = 'WinLux-Updater'\n\
         $req.Timeout = 15000\n\
         $req.ReadWriteTimeout = 15000\n\
         $req.AllowAutoRedirect = $true\n\
         $resp = $null; $sr = $null\n\
         try {{\n\
           $resp = $req.GetResponse()\n\
           $sr = [System.IO.StreamReader]::new($resp.GetResponseStream(), [System.Text.Encoding]::UTF8)\n\
           $sr.ReadToEnd()\n\
         }} finally {{\n\
           if ($sr) {{ $sr.Dispose() }}\n\
           if ($resp) {{ $resp.Close() }}\n\
         }}"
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
fn choose_best_candidate(
    stable: Option<ReleaseCandidate>,
    rolling: Option<ReleaseCandidate>,
) -> Option<ReleaseCandidate> {
    match (stable, rolling) {
        (Some(s), Some(r)) => {
            let s_sem = s.version.as_deref().and_then(parse_semver);
            let r_sem = r.version.as_deref().and_then(parse_semver);
            match (s_sem, r_sem) {
                (Some(ss), Some(rs)) if ss > rs => Some(s),
                (Some(_), None) => Some(s),
                _ => Some(r),
            }
        }
        (Some(s), None) => Some(s),
        (None, Some(r)) => Some(r),
        (None, None) => None,
    }
}

#[cfg(windows)]
fn probe_cdn_candidates(current_exe: &std::path::Path) -> anyhow::Result<(String, Option<ReleaseCandidate>)> {
    let escaped_exe = current_exe.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         function Get-Utf8Url([string]$u) {{\n\
           $resp = $null; $sr = $null\n\
           try {{\n\
             $req = [System.Net.HttpWebRequest]::Create($u)\n\
             $req.Method = 'GET'\n\
             $req.UserAgent = 'WinLux-Updater'\n\
             $req.Timeout = 15000\n\
             $req.ReadWriteTimeout = 15000\n\
             $req.AllowAutoRedirect = $true\n\
             $resp = $req.GetResponse()\n\
             $sr = [System.IO.StreamReader]::new($resp.GetResponseStream(), [System.Text.Encoding]::UTF8)\n\
             return $sr.ReadToEnd()\n\
           }} catch {{\n\
             return ''\n\
           }} finally {{\n\
             if ($sr) {{ $sr.Dispose() }}\n\
             if ($resp) {{ $resp.Close() }}\n\
           }}\n\
         }}\n\
         $curHash = (Get-FileHash -Algorithm SHA256 -Path '{escaped_exe}').Hash.ToLower()\n\
         $stableTag = ''\n\
         $resp = $null\n\
         try {{\n\
           $req = [System.Net.HttpWebRequest]::Create('https://github.com/{GITHUB_REPO}/releases/latest')\n\
           $req.Method = 'HEAD'\n\
           $req.UserAgent = 'WinLux-Updater'\n\
           $req.Timeout = 15000\n\
           $req.AllowAutoRedirect = $true\n\
           $resp = $req.GetResponse()\n\
           $finalUri = $resp.ResponseUri.AbsoluteUri\n\
           if ($finalUri -match '/releases/tag/([^/?#]+)$') {{ $stableTag = $Matches[1] }}\n\
         }} catch {{ }} finally {{\n\
           if ($resp) {{ $resp.Close() }}\n\
         }}\n\
         $stableSums = ''\n\
         if ($stableTag -ne '') {{\n\
           $stableSums = Get-Utf8Url ('https://github.com/{GITHUB_REPO}/releases/download/' + $stableTag + '/SHA256SUMS.txt')\n\
         }}\n\
         $rollingInfo = Get-Utf8Url 'https://github.com/{GITHUB_REPO}/releases/download/latest-main/BUILD_INFO.json'\n\
         $rollingSums = Get-Utf8Url 'https://github.com/{GITHUB_REPO}/releases/download/latest-main/SHA256SUMS.txt'\n\
         [PSCustomObject]@{{\n\
           currentHash = $curHash\n\
           stableTag = $stableTag\n\
           stableSums = $stableSums\n\
           rollingInfo = $rollingInfo\n\
           rollingSums = $rollingSums\n\
         }} | ConvertTo-Json -Compress"
    );

    let json_out = run_ps(&script)?;
    let val: serde_json::Value = serde_json::from_str(&json_out)
        .map_err(|e| anyhow::anyhow!("Invalid CDN updater response: {e}"))?;

    let current_hash = val["currentHash"].as_str().unwrap_or("").trim().to_string();
    let stable_tag = val["stableTag"].as_str().unwrap_or("").trim().to_string();
    let stable_sums = val["stableSums"].as_str().unwrap_or("");
    let rolling_info = val["rollingInfo"].as_str().unwrap_or("");
    let rolling_sums = val["rollingSums"].as_str().unwrap_or("");

    let stable = if !stable_tag.is_empty() && !stable_sums.trim().is_empty() {
        let exe_url = format!(
            "https://github.com/{GITHUB_REPO}/releases/download/{stable_tag}/WinLux.exe"
        );
        let sums_url = format!(
            "https://github.com/{GITHUB_REPO}/releases/download/{stable_tag}/SHA256SUMS.txt"
        );
        Some(ReleaseCandidate {
            version: parse_semver(&stable_tag).map(|(a, b, c)| format!("{a}.{b}.{c}")),
            commit: None,
            exe_hash: parse_sha256_for_asset(stable_sums, "WinLux.exe"),
            tag: stable_tag,
            exe_url,
            sums_url,
        })
    } else {
        None
    };

    let rolling = if !rolling_sums.trim().is_empty() || !rolling_info.trim().is_empty() {
        let mut version = None;
        let mut commit = None;
        if let Ok(info_val) = serde_json::from_str::<serde_json::Value>(rolling_info) {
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
        Some(ReleaseCandidate {
            tag: "latest-main".to_string(),
            version,
            commit,
            exe_url: format!(
                "https://github.com/{GITHUB_REPO}/releases/download/latest-main/WinLux.exe"
            ),
            exe_hash: parse_sha256_for_asset(rolling_sums, "WinLux.exe"),
            sums_url: format!(
                "https://github.com/{GITHUB_REPO}/releases/download/latest-main/SHA256SUMS.txt"
            ),
        })
    } else {
        None
    };

    Ok((current_hash, choose_best_candidate(stable, rolling)))
}

#[cfg(windows)]
fn fetch_api_release_candidate(api_url: &str) -> Option<ReleaseCandidate> {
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
fn fetch_current_and_best_candidate(
    current_exe: &std::path::Path,
) -> anyhow::Result<(String, ReleaseCandidate)> {
    // Fast CDN-direct single-process probe (0 GitHub REST API calls, no rate limit).
    if let Ok((cur_hash, Some(cand))) = probe_cdn_candidates(current_exe) {
        if !cur_hash.is_empty() {
            return Ok((cur_hash, cand));
        }
    }

    // Fallback to GitHub REST API if direct CDN lookup failed.
    let stable = fetch_api_release_candidate(LATEST_STABLE_API);
    let rolling = fetch_api_release_candidate(LATEST_MAIN_API);
    let cand = choose_best_candidate(stable, rolling)
        .ok_or_else(|| anyhow::anyhow!("Could not reach GitHub Releases for WinLux updates."))?;
    let cur_hash = file_sha256_lower(current_exe)?;
    Ok((cur_hash, cand))
}

#[cfg(windows)]
fn stream_download_exe(
    url: &str,
    out_path: &std::path::Path,
    label: &str,
    tx: &Sender<UpdateEvent>,
) -> anyhow::Result<()> {
    use std::io::{BufRead, BufReader, Read};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let escaped_url = url.replace('\'', "''");
    let escaped_out = out_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $req = [System.Net.HttpWebRequest]::Create('{escaped_url}')\n\
         $req.Method = 'GET'\n\
         $req.UserAgent = 'WinLux-Updater'\n\
         $req.Timeout = 30000\n\
         $req.ReadWriteTimeout = 30000\n\
         $req.AllowAutoRedirect = $true\n\
         $resp = $null; $in = $null; $out = $null\n\
         try {{\n\
           $resp = $req.GetResponse()\n\
           $total = [int64]$resp.ContentLength\n\
           $in = $resp.GetResponseStream()\n\
           $out = [System.IO.File]::Create('{escaped_out}')\n\
           $buf = New-Object byte[] 262144\n\
           $written = [int64]0\n\
           $sw = [System.Diagnostics.Stopwatch]::StartNew()\n\
           $lastEmit = [int64]-150\n\
           while (($n = $in.Read($buf, 0, $buf.Length)) -gt 0) {{\n\
             $out.Write($buf, 0, $n)\n\
             $written += $n\n\
             $ms = $sw.ElapsedMilliseconds\n\
             if (($ms - $lastEmit) -ge 120) {{\n\
               $lastEmit = $ms\n\
               [Console]::Out.WriteLine(\"PROGRESS:${{written}}:${{total}}\")\n\
               [Console]::Out.Flush()\n\
             }}\n\
           }}\n\
           [Console]::Out.WriteLine(\"PROGRESS:${{written}}:${{total}}\")\n\
           [Console]::Out.Flush()\n\
         }} finally {{\n\
           if ($out) {{ $out.Dispose() }}\n\
           if ($in) {{ $in.Dispose() }}\n\
           if ($resp) {{ $resp.Close() }}\n\
         }}"
    );

    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to launch update downloader: {e}"))?;

    let stderr_handle = child.stderr.take().map(|mut err| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        })
    });

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(rest) = line.trim().strip_prefix("PROGRESS:") {
                let mut parts = rest.split(':');
                let written = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                let total = parts.next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                if total > 0 {
                    let pct = ((written as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
                    let w_mb = written as f64 / (1024.0 * 1024.0);
                    let t_mb = total as f64 / (1024.0 * 1024.0);
                    let _ = tx.send(UpdateEvent::Status(format!(
                        "Downloading {label} ({w_mb:.1} / {t_mb:.1} MiB • {pct:.0}%)..."
                    )));
                } else {
                    let w_mb = written as f64 / (1024.0 * 1024.0);
                    let _ = tx.send(UpdateEvent::Status(format!(
                        "Downloading {label} ({w_mb:.1} MiB)..."
                    )));
                }
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| anyhow::anyhow!("Failed waiting for update downloader: {e}"))?;
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(out_path);
        let detail = stderr.trim();
        anyhow::bail!(
            "{}",
            if detail.is_empty() {
                "Update download failed."
            } else {
                detail
            }
        );
    }
    Ok(())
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
    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let (current_hash, cand) = fetch_current_and_best_candidate(&current_exe)?;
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

    let current_exe = std::env::current_exe()
        .map_err(|e| anyhow::anyhow!("Cannot locate running executable: {e}"))?;
    let (current_hash, cand) = fetch_current_and_best_candidate(&current_exe)?;
    let label = display_tag_for(&cand);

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

    stream_download_exe(&cand.exe_url, &new_exe, &label, tx)?;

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

    /// Live network check of the real updater path (run with `--ignored`).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_updater_probe_and_download() {
        let exe = std::env::current_exe().unwrap();
        let (cur_hash, cand) = fetch_current_and_best_candidate(&exe).expect("probe failed");
        println!("cur_hash={cur_hash}");
        println!(
            "cand tag={} version={:?} commit={:?} exe_hash={:?} url={}",
            cand.tag, cand.version, cand.commit, cand.exe_hash, cand.exe_url
        );
        for old in ["0.9.0", "0.10.0", "0.11.0"] {
            let newer = is_remote_newer(
                old,
                "0000000",
                &cur_hash,
                cand.version.as_deref(),
                cand.commit.as_deref(),
                cand.exe_hash.as_deref(),
            );
            println!("from v{old}: update available = {newer}");
            assert!(newer, "v{old} should see an update");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let out = std::env::temp_dir().join("winlux-updater-live-test.exe");
        stream_download_exe(&cand.exe_url, &out, &display_tag_for(&cand), &tx).expect("download failed");
        let statuses: Vec<String> = rx
            .try_iter()
            .filter_map(|e| match e {
                UpdateEvent::Status(s) => Some(s),
                _ => None,
            })
            .collect();
        println!("progress events={} last={:?}", statuses.len(), statuses.last());
        let got = file_sha256_lower(&out).unwrap();
        println!("downloaded sha={got}");
        assert_eq!(Some(got), cand.exe_hash);
        let _ = std::fs::remove_file(out);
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

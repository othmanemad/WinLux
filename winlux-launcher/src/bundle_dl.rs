use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;

#[cfg(windows)]
const GITHUB_REPO: &str = "pittyright-sudo/WinLux";
#[cfg(windows)]
const GITHUB_RELEASES_TAG_API: &str =
    "https://api.github.com/repos/pittyright-sudo/WinLux/releases/tags";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleDlStage {
    Connecting,
    Downloading,
    Reassembling,
    Verifying,
    Ready,
}

#[derive(Debug, Clone)]
pub struct BundleDlStats {
    pub stage: BundleDlStage,
    pub overall_frac: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
    pub current_file: String,
    pub parts_done: usize,
    pub parts_total: usize,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub enum BundleDlEvent {
    Progress(BundleDlStats),
    Finished {
        dir: PathBuf,
        total_bytes: u64,
        elapsed_secs: f64,
    },
    Cancelled,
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

pub fn approximate_bundle_size_label(distro_id: &str) -> &'static str {
    match distro_id.trim().to_ascii_lowercase().as_str() {
        "cachyos" => "~2.3 GiB",
        "ubuntu" => "~1.3 GiB",
        "fedora" => "~606 MiB",
        "nobara" => "~1.5 GiB",
        "bazzite" => "~4.1 GiB",
        _ => "",
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bps: f64) -> String {
    if bps <= 0.0 || !bps.is_finite() {
        return "--".to_string();
    }
    const MB: f64 = 1_000_000.0;
    const KB: f64 = 1_000.0;
    if bps >= MB {
        format!("{:.1} MB/s", bps / MB)
    } else if bps >= KB {
        format!("{:.0} KB/s", bps / KB)
    } else {
        format!("{:.0} B/s", bps)
    }
}

pub fn format_eta(secs: u64) -> String {
    if secs == 0 {
        "< 1s".to_string()
    } else if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        format!("{m}m {s:02}s")
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m:02}m")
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

/// Returns `(download_plan, is_multipart)` parsed from `SHA256SUMS.txt`.
pub fn plan_bundle_assets_from_sums(sums_text: &str) -> anyhow::Result<(Vec<String>, bool)> {
    let mut names = Vec::new();
    for line in sums_text.lines() {
        let mut parts = line.trim().split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        names.push(raw_name.trim_start_matches('*').to_string());
    }

    let mut plan = Vec::new();
    for req in ["winlux-manifest.json", "winlux-grubx64.efi"] {
        if let Some(found) = names.iter().find(|n| n.eq_ignore_ascii_case(req)) {
            plan.push(found.clone());
        } else {
            anyhow::bail!("Bundle checksum list is missing {req}.");
        }
    }

    let parts = collect_sorted_rootfs_parts(&names);
    if !parts.is_empty() {
        plan.extend(parts);
        Ok((plan, true))
    } else if let Some(single) = names
        .iter()
        .find(|n| n.eq_ignore_ascii_case("rootfs.img.zst"))
    {
        plan.push(single.clone());
        Ok((plan, false))
    } else {
        anyhow::bail!("Bundle release does not list rootfs.img.zst or split parts.");
    }
}

pub fn start_official_bundle_download(
    distro_id: String,
    dest_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    tx: Sender<BundleDlEvent>,
) {
    thread::spawn(move || {
        #[cfg(windows)]
        {
            match download_bundle_windows(&distro_id, &dest_dir, &cancel, &tx) {
                Ok(true) => {}
                Ok(false) => {
                    let _ = tx.send(BundleDlEvent::Cancelled);
                }
                Err(err) => {
                    let _ = tx.send(BundleDlEvent::Failed(format!("{err:#}")));
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&distro_id, &dest_dir, &cancel);
            let _ = tx.send(BundleDlEvent::Failed(
                "Prebuilt unofficial bundle download is available on Windows live builds.".to_string(),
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
fn fetch_utf8_url(url: &str) -> anyhow::Result<String> {
    let escaped = url.replace('\'', "''");
    run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $req = [System.Net.HttpWebRequest]::Create('{escaped}')\n\
         $req.Method = 'GET'\n\
         $req.UserAgent = 'WinLux-BundleDownloader'\n\
         $req.Timeout = 20000\n\
         $req.ReadWriteTimeout = 20000\n\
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
fn fetch_asset_sizes(
    urls: &[(String, String)],
) -> std::collections::HashMap<String, u64> {
    let mut map = std::collections::HashMap::new();
    if urls.is_empty() {
        return map;
    }
    let mut ps_entries = String::new();
    for (name, url) in urls {
        let n = name.replace('\'', "''");
        let u = url.replace('\'', "''");
        ps_entries.push_str(&format!("@{{ name = '{n}'; url = '{u}' }},"));
    }
    let script = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $items = @({ps_entries})\n\
         $out = @{{}}\n\
         foreach ($it in $items) {{\n\
           $resp = $null\n\
           try {{\n\
             $req = [System.Net.HttpWebRequest]::Create($it.url)\n\
             $req.Method = 'HEAD'\n\
             $req.UserAgent = 'WinLux-BundleDownloader'\n\
             $req.Timeout = 15000\n\
             $req.AllowAutoRedirect = $true\n\
             $resp = $req.GetResponse()\n\
             $len = [int64]$resp.ContentLength\n\
             if ($len -gt 0) {{ $out[$it.name] = $len }}\n\
           }} catch {{ }} finally {{\n\
             if ($resp) {{ $resp.Close() }}\n\
           }}\n\
         }}\n\
         ConvertTo-Json -InputObject $out -Compress"
    );
    if let Ok(json_str) = run_ps(&script) {
        if let Ok(serde_json::Value::Object(obj)) = serde_json::from_str(&json_str) {
            for (k, v) in obj {
                if let Some(sz) = v.as_u64() {
                    map.insert(k, sz);
                }
            }
        }
    }
    map
}

#[cfg(windows)]
fn stream_sha256_verify(
    path: &std::path::Path,
    expected: &str,
    asset_label: &str,
    overall_start: f32,
    overall_end: f32,
    parts_done: usize,
    parts_total: usize,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<BundleDlEvent>,
) -> anyhow::Result<bool> {
    use std::io::{BufRead, BufReader, Read};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicU64;
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let escaped = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $fs = $null; $sha = $null\n\
         try {{\n\
           $fs = [System.IO.File]::OpenRead('{escaped}')\n\
           $total = [int64]$fs.Length\n\
           $sha = [System.Security.Cryptography.SHA256]::Create()\n\
           $buf = New-Object byte[] 4194304\n\
           $hashed = [int64]0\n\
           $sw = [System.Diagnostics.Stopwatch]::StartNew()\n\
           $lastEmit = [int64]-150\n\
           while (($n = $fs.Read($buf, 0, $buf.Length)) -gt 0) {{\n\
             [void]$sha.TransformBlock($buf, 0, $n, $buf, 0)\n\
             $hashed += $n\n\
             $ms = $sw.ElapsedMilliseconds\n\
             if (($ms - $lastEmit) -ge 120) {{\n\
               $lastEmit = $ms\n\
               [Console]::Out.WriteLine(\"PROGRESS:${{hashed}}:${{total}}\")\n\
               [Console]::Out.Flush()\n\
             }}\n\
           }}\n\
           [void]$sha.TransformFinalBlock($buf, 0, 0)\n\
           $hex = ([System.BitConverter]::ToString($sha.Hash) -replace '-', '').ToLower()\n\
           [Console]::Out.WriteLine(\"PROGRESS:${{hashed}}:${{total}}\")\n\
           [Console]::Out.WriteLine(\"HASH:$hex\")\n\
           [Console]::Out.Flush()\n\
         }} finally {{\n\
           if ($sha) {{ $sha.Dispose() }}\n\
           if ($fs) {{ $fs.Dispose() }}\n\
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
        .map_err(|e| anyhow::anyhow!("Failed to run SHA-256 verifier: {e}"))?;

    let hashed_atomic = Arc::new(AtomicU64::new(0));
    let total_atomic = Arc::new(AtomicU64::new(file_size));
    let hash_result = Arc::new(std::sync::Mutex::new(String::new()));

    let h_ref = Arc::clone(&hashed_atomic);
    let t_ref = Arc::clone(&total_atomic);
    let r_ref = Arc::clone(&hash_result);
    let stdout_handle = child.stdout.take().map(|out| {
        thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let tr = line.trim();
                if let Some(rest) = tr.strip_prefix("PROGRESS:") {
                    let mut p = rest.split(':');
                    if let Some(v) = p.next().and_then(|s| s.parse::<u64>().ok()) {
                        h_ref.store(v, Ordering::Relaxed);
                    }
                    if let Some(t) = p.next().and_then(|s| s.parse::<u64>().ok()) {
                        if t > 0 {
                            t_ref.store(t, Ordering::Relaxed);
                        }
                    }
                } else if let Some(hex) = tr.strip_prefix("HASH:") {
                    if let Ok(mut g) = r_ref.lock() {
                        *g = hex.trim().to_ascii_lowercase();
                    }
                }
            }
        })
    });

    let stderr_handle = child.stderr.take().map(|mut err| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        })
    });

    let mut last_bytes = 0u64;
    let mut last_time = Instant::now();
    let mut ema_bps = 0.0_f64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stdout_handle {
                let _ = h.join();
            }
            return Ok(false);
        }

        let done = hashed_atomic.load(Ordering::Relaxed);
        let tot = total_atomic.load(Ordering::Relaxed).max(1);
        let now = Instant::now();
        let dt = now.duration_since(last_time).as_secs_f64();
        if dt >= 0.15 {
            let inst = done.saturating_sub(last_bytes) as f64 / dt;
            ema_bps = if ema_bps <= 0.0 {
                inst
            } else {
                0.30 * inst + 0.70 * ema_bps
            };
            last_bytes = done;
            last_time = now;
        }
        let frac_local = (done as f32 / tot as f32).clamp(0.0, 1.0);
        let overall = overall_start + frac_local * (overall_end - overall_start);
        let eta = if ema_bps > 1024.0 && tot > done {
            Some(((tot - done) as f64 / ema_bps).ceil() as u64)
        } else {
            None
        };
        let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
            stage: BundleDlStage::Verifying,
            overall_frac: overall,
            downloaded_bytes: done,
            total_bytes: tot,
            speed_bps: ema_bps,
            eta_secs: eta,
            current_file: asset_label.to_string(),
            parts_done,
            parts_total,
            detail: format!("Verifying SHA-256 of {asset_label}..."),
        }));

        if child.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }

    let status = child.wait()?;
    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    if !status.success() {
        let d = stderr.trim();
        anyhow::bail!(
            "{}",
            if d.is_empty() {
                format!("SHA-256 verification failed for {asset_label}")
            } else {
                d.to_string()
            }
        );
    }

    let actual = hash_result
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    if actual.len() != 64 || !actual.chars().all(|c| c.is_ascii_hexdigit()) {
        anyhow::bail!("Could not compute valid SHA-256 hash for {asset_label}.");
    }
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = std::fs::remove_file(path);
        anyhow::bail!(
            "SHA-256 mismatch for {asset_label}! Expected {}, got {}.",
            &expected[..12],
            &actual[..12]
        );
    }
    Ok(true)
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn stream_download_asset(
    url: &str,
    final_path: &std::path::Path,
    asset_name: &str,
    completed_before: u64,
    total_bundle_bytes: u64,
    parts_done: usize,
    parts_total: usize,
    detail: &str,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<BundleDlEvent>,
) -> anyhow::Result<Option<u64>> {
    use std::io::{BufRead, BufReader, Read};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicU64;
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let tmp_path = tmp_path_for(final_path);
    if tmp_path.is_file() {
        clear_readonly(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);
    }

    let escaped_url = url.replace('\'', "''");
    let escaped_tmp = tmp_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $req = [System.Net.HttpWebRequest]::Create('{escaped_url}')\n\
         $req.Method = 'GET'\n\
         $req.UserAgent = 'WinLux-BundleDownloader'\n\
         $req.Timeout = 30000\n\
         $req.ReadWriteTimeout = 60000\n\
         $req.AllowAutoRedirect = $true\n\
         $resp = $null; $in = $null; $out = $null\n\
         try {{\n\
           $resp = $req.GetResponse()\n\
           $total = [int64]$resp.ContentLength\n\
           $in = $resp.GetResponseStream()\n\
           $out = [System.IO.File]::Create('{escaped_tmp}')\n\
           $buf = New-Object byte[] 1048576\n\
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
        .map_err(|e| anyhow::anyhow!("Failed to launch PowerShell stream downloader: {e}"))?;

    let written_atomic = Arc::new(AtomicU64::new(0));
    let file_total_atomic = Arc::new(AtomicU64::new(0));
    let w_ref = Arc::clone(&written_atomic);
    let t_ref = Arc::clone(&file_total_atomic);
    let stdout_handle = child.stdout.take().map(|out| {
        thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(rest) = line.trim().strip_prefix("PROGRESS:") {
                    let mut p = rest.split(':');
                    if let Some(v) = p.next().and_then(|s| s.parse::<u64>().ok()) {
                        w_ref.store(v, Ordering::Relaxed);
                    }
                    if let Some(t) = p.next().and_then(|s| s.parse::<i64>().ok()) {
                        if t > 0 {
                            t_ref.store(t as u64, Ordering::Relaxed);
                        }
                    }
                }
            }
        })
    });

    let stderr_handle = child.stderr.take().map(|mut err| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        })
    });

    let mut last_bytes = 0u64;
    let mut last_time = Instant::now();
    let mut ema_bps = 0.0_f64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stdout_handle {
                let _ = h.join();
            }
            let _ = std::fs::remove_file(&tmp_path);
            return Ok(None);
        }

        let cur_written = written_atomic.load(Ordering::Relaxed);
        let cur_file_total = file_total_atomic.load(Ordering::Relaxed);
        let agg_done = completed_before.saturating_add(cur_written);
        let agg_total = total_bundle_bytes.max(agg_done).max(cur_file_total);

        let now = Instant::now();
        let dt = now.duration_since(last_time).as_secs_f64();
        if dt >= 0.15 {
            let inst = cur_written.saturating_sub(last_bytes) as f64 / dt;
            ema_bps = if ema_bps <= 0.0 {
                inst
            } else {
                0.25 * inst + 0.75 * ema_bps
            };
            last_bytes = cur_written;
            last_time = now;
        }

        let dl_ratio = if agg_total > 0 {
            (agg_done as f32 / agg_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let overall_frac = 0.03 + dl_ratio * 0.85;
        let eta_secs = if ema_bps > 1024.0 && agg_total > agg_done {
            Some(((agg_total - agg_done) as f64 / ema_bps).ceil() as u64)
        } else {
            None
        };

        let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
            stage: BundleDlStage::Downloading,
            overall_frac,
            downloaded_bytes: agg_done,
            total_bytes: agg_total,
            speed_bps: ema_bps,
            eta_secs,
            current_file: asset_name.to_string(),
            parts_done,
            parts_total,
            detail: detail.to_string(),
        }));

        if child.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }

    let status = child.wait()?;
    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    let stderr = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        let d = stderr.trim();
        anyhow::bail!(
            "{}",
            if d.is_empty() {
                format!("Failed downloading {asset_name}.")
            } else {
                d.to_string()
            }
        );
    }

    promote_file(&tmp_path, final_path)?;
    let final_size = std::fs::metadata(final_path).map(|m| m.len()).unwrap_or(0);
    Ok(Some(final_size))
}

#[cfg(windows)]
fn tmp_path_for(final_path: &std::path::Path) -> PathBuf {
    let mut name = final_path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".part_dl");
    final_path.with_file_name(name)
}

#[cfg(windows)]
fn clear_readonly(path: &std::path::Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perm = meta.permissions();
        if perm.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = std::fs::set_permissions(path, perm);
        }
    }
}

/// Deletes a file, retrying for a few seconds in case antivirus or another
/// process briefly holds it open. Returns Ok(()) if it is gone.
#[cfg(windows)]
fn remove_file_with_retry(path: &std::path::Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..16u64 {
        if !path.exists() {
            return Ok(());
        }
        clear_readonly(path);
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => last_err = Some(e),
        }
        thread::sleep(std::time::Duration::from_millis(200 + attempt * 100));
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("file is locked")))
}

/// Atomically moves a finished `.part_dl` download into place. Retries while
/// Windows Defender / indexers scan the fresh file, then falls back to copy.
#[cfg(windows)]
fn promote_file(tmp: &std::path::Path, final_path: &std::path::Path) -> anyhow::Result<()> {
    let in_use_msg = |e: &std::io::Error| {
        anyhow::anyhow!(
            "Could not save {} because it is in use by another program ({e}). Close any other WinLux window (or anything else using this folder) and click Download Bundle again — the already-downloaded data will be reused.",
            final_path.display()
        )
    };
    if let Err(e) = remove_file_with_retry(final_path) {
        return Err(in_use_msg(&e));
    }
    let mut last_err = None;
    for attempt in 0..16u64 {
        clear_readonly(tmp);
        match std::fs::rename(tmp, final_path) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
        thread::sleep(std::time::Duration::from_millis(200 + attempt * 100));
    }
    // Fallback: copy then delete the temp file.
    if std::fs::copy(tmp, final_path).is_ok() {
        let _ = remove_file_with_retry(tmp);
        return Ok(());
    }
    let e = last_err.unwrap_or_else(|| std::io::Error::other("rename failed"));
    Err(in_use_msg(&e))
}

/// Exclusive per-folder lock so two WinLux windows never download into the
/// same folder at once (which caused "Access is denied" on finalize).
#[cfg(windows)]
struct DirLock {
    file: Option<std::fs::File>,
    path: PathBuf,
}

#[cfg(windows)]
impl Drop for DirLock {
    fn drop(&mut self) {
        // Close the handle first, then delete the lock file.
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(windows)]
fn acquire_dir_lock(dir: &std::path::Path) -> anyhow::Result<DirLock> {
    use std::os::windows::fs::OpenOptionsExt;
    let path = dir.join(".winlux-download.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(0)
        .open(&path)
        .map_err(|_| {
            anyhow::anyhow!(
                "Another WinLux window is already downloading into {}. Close it (or let it finish) and try again.",
                dir.display()
            )
        })?;
    Ok(DirLock {
        file: Some(file),
        path,
    })
}

#[cfg(windows)]
fn fetch_sums_and_urls(
    distro_id: &str,
    tag: &str,
) -> anyhow::Result<(String, std::collections::HashMap<String, String>)> {
    let base_dl = format!("https://github.com/{GITHUB_REPO}/releases/download/{tag}");
    let sums_url = format!("{base_dl}/SHA256SUMS.txt");

    // CDN-first: zero GitHub REST API calls.
    if let Ok(sums_text) = fetch_utf8_url(&sums_url) {
        if let Ok((plan, _)) = plan_bundle_assets_from_sums(&sums_text) {
            let mut map = std::collections::HashMap::new();
            for name in plan {
                map.insert(name.clone(), format!("{base_dl}/{name}"));
            }
            return Ok((sums_text, map));
        }
    }

    // Fallback: GitHub Releases REST API.
    let api_url = format!("{GITHUB_RELEASES_TAG_API}/{tag}");
    let meta_json = match run_ps(&format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         $rel = Invoke-RestMethod -Uri '{api_url}' -Headers @{{ 'User-Agent' = 'WinLux-BundleDownloader'; 'Accept' = 'application/vnd.github+json' }} -TimeoutSec 30\n\
         $assets = @($rel.assets | ForEach-Object {{ [PSCustomObject]@{{ name = [string]$_.name; url = [string]$_.browser_download_url }} }})\n\
         ConvertTo-Json -InputObject $assets -Compress"
    )) {
        Ok(s) => s,
        Err(_) => anyhow::bail!(
            "Prebuilt unofficial bundle for {distro_id} ({tag}) is not published yet. Trigger 'Build Persistent Bundles' on GitHub Actions or use an ISO / local bundle."
        ),
    };

    let raw_val: serde_json::Value = serde_json::from_str(&meta_json)
        .map_err(|e| anyhow::anyhow!("Invalid release assets JSON: {e}"))?;
    let assets_arr = match raw_val {
        serde_json::Value::Array(a) => a,
        other => vec![other],
    };
    let mut url_map = std::collections::HashMap::<String, String>::new();
    for item in &assets_arr {
        if let (Some(n), Some(u)) = (item["name"].as_str(), item["url"].as_str()) {
            url_map.insert(n.to_string(), u.to_string());
        }
    }
    let sums_text = if let Some(u) = url_map.get("SHA256SUMS.txt") {
        fetch_utf8_url(u).unwrap_or_default()
    } else {
        String::new()
    };
    Ok((sums_text, url_map))
}

#[cfg(windows)]
fn download_bundle_windows(
    distro_id: &str,
    dest_dir: &PathBuf,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<BundleDlEvent>,
) -> anyhow::Result<bool> {
    use std::io::{Read, Write};
    use std::time::Instant;

    let started = Instant::now();
    let tag = official_bundle_tag(distro_id).ok_or_else(|| {
        anyhow::anyhow!("No prebuilt unofficial persistent bundle is configured for '{distro_id}'.")
    })?;

    let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
        stage: BundleDlStage::Connecting,
        overall_frac: 0.01,
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bps: 0.0,
        eta_secs: None,
        current_file: tag.to_string(),
        parts_done: 0,
        parts_total: 0,
        detail: format!("Connecting to unofficial {tag} release..."),
    }));

    if cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }

    let (sums_text, url_map) = fetch_sums_and_urls(distro_id, tag)?;
    let (plan, is_multipart) = plan_bundle_assets_from_sums(&sums_text)?;

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| anyhow::anyhow!("Create bundle dir {}: {e}", dest_dir.display()))?;
    let _dir_lock = acquire_dir_lock(dest_dir)?;
    if !sums_text.is_empty() {
        let _ = std::fs::write(dest_dir.join("SHA256SUMS.txt"), sums_text.as_bytes());
    }

    // Fast path: if all final files already exist and match SHA-256, finish immediately.
    let final_rootfs = dest_dir.join("rootfs.img.zst");
    let final_manifest = dest_dir.join("winlux-manifest.json");
    let final_efi = dest_dir.join("winlux-grubx64.efi");
    if final_rootfs.is_file() && final_manifest.is_file() && final_efi.is_file() {
        let mut all_ok = true;
        for (name, p) in [
            ("winlux-manifest.json", &final_manifest),
            ("winlux-grubx64.efi", &final_efi),
            ("rootfs.img.zst", &final_rootfs),
        ] {
            if let Some(exp) = crate::updater::parse_sha256_for_asset(&sums_text, name) {
                match stream_sha256_verify(p, &exp, name, 0.10, 0.99, 1, 1, cancel, tx) {
                    Ok(true) => {}
                    Ok(false) => return Ok(false),
                    Err(_) => {
                        all_ok = false;
                        break;
                    }
                }
            }
        }
        if all_ok {
            let total_sz = std::fs::metadata(&final_rootfs).map(|m| m.len()).unwrap_or(0);
            let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
                stage: BundleDlStage::Ready,
                overall_frac: 1.0,
                downloaded_bytes: total_sz,
                total_bytes: total_sz,
                speed_bps: 0.0,
                eta_secs: Some(0),
                current_file: "rootfs.img.zst".to_string(),
                parts_done: 1,
                parts_total: 1,
                detail: format!("Existing {distro_id} bundle verified!"),
            }));
            let _ = tx.send(BundleDlEvent::Finished {
                dir: dest_dir.clone(),
                total_bytes: total_sz,
                elapsed_secs: started.elapsed().as_secs_f64(),
            });
            return Ok(true);
        }
    }

    let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
        stage: BundleDlStage::Connecting,
        overall_frac: 0.02,
        downloaded_bytes: 0,
        total_bytes: 0,
        speed_bps: 0.0,
        eta_secs: None,
        current_file: tag.to_string(),
        parts_done: 0,
        parts_total: plan.len(),
        detail: "Checking download size for all bundle files...".to_string(),
    }));

    let url_pairs: Vec<(String, String)> = plan
        .iter()
        .filter_map(|name| url_map.get(name).map(|u| (name.clone(), u.clone())))
        .collect();
    let size_map = fetch_asset_sizes(&url_pairs);
    let total_bundle_bytes: u64 = plan
        .iter()
        .filter_map(|n| size_map.get(n).copied())
        .sum();

    let parts_total = plan.len();
    let mut completed_bytes: u64 = 0;
    let mut part_paths: Vec<PathBuf> = Vec::new();

    for (idx, asset_name) in plan.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let url = url_map
            .get(asset_name)
            .ok_or_else(|| anyhow::anyhow!("Release '{tag}' is missing URL for {asset_name}."))?;
        let target_path = dest_dir.join(asset_name);
        let expected_sz_for_asset = size_map.get(asset_name).copied().unwrap_or(0);
        let exp_hash_for_asset = crate::updater::parse_sha256_for_asset(&sums_text, asset_name);
        let progress_frac = if total_bundle_bytes > 0 {
            0.03 + (completed_bytes as f32 / total_bundle_bytes as f32) * 0.85
        } else {
            0.05
        };

        // Salvage: a fully-downloaded `.part_dl` left behind by an interrupted
        // finalize step is verified and promoted instead of re-downloaded.
        let mut skip_download = false;
        let leftover_tmp = tmp_path_for(&target_path);
        if leftover_tmp.is_file() {
            let tmp_sz = std::fs::metadata(&leftover_tmp).map(|m| m.len()).unwrap_or(0);
            let size_ok = expected_sz_for_asset > 0 && tmp_sz == expected_sz_for_asset;
            if size_ok {
                if let Some(ref exp_hash) = exp_hash_for_asset {
                    match stream_sha256_verify(
                        &leftover_tmp,
                        exp_hash,
                        asset_name,
                        progress_frac,
                        progress_frac,
                        idx,
                        parts_total,
                        cancel,
                        tx,
                    ) {
                        Ok(true) => {
                            promote_file(&leftover_tmp, &target_path)?;
                            completed_bytes = completed_bytes.saturating_add(tmp_sz);
                            skip_download = true;
                        }
                        Ok(false) => return Ok(false),
                        Err(_) => {}
                    }
                }
            }
            if !skip_download {
                let _ = remove_file_with_retry(&leftover_tmp);
            }
        }

        // Resume: skip already-downloaded files whose size + SHA-256 already match.
        if !skip_download && target_path.is_file() {
            let local_sz = std::fs::metadata(&target_path).map(|m| m.len()).unwrap_or(0);
            let expected_sz = size_map.get(asset_name).copied().unwrap_or(0);
            if expected_sz == 0 || local_sz == expected_sz {
                if let Some(exp_hash) = crate::updater::parse_sha256_for_asset(&sums_text, asset_name)
                {
                    let dl_frac = if total_bundle_bytes > 0 {
                        0.03 + (completed_bytes as f32 / total_bundle_bytes as f32) * 0.85
                    } else {
                        0.05
                    };
                    if let Ok(true) = stream_sha256_verify(
                        &target_path,
                        &exp_hash,
                        asset_name,
                        dl_frac,
                        dl_frac,
                        idx,
                        parts_total,
                        cancel,
                        tx,
                    ) {
                        completed_bytes = completed_bytes.saturating_add(local_sz);
                        skip_download = true;
                    } else if cancel.load(Ordering::Relaxed) {
                        return Ok(false);
                    }
                }
            }
        }

        // A stale/partial copy (e.g. from an older WinLux build) must be removable
        // BEFORE spending minutes downloading; otherwise fail fast with a clear message.
        if !skip_download && target_path.exists() {
            if let Err(e) = remove_file_with_retry(&target_path) {
                anyhow::bail!(
                    "{} is in use by another program ({e}). Close any other WinLux window and try again.",
                    target_path.display()
                );
            }
        }

        if !skip_download {
            let detail = if is_multipart && asset_name.starts_with("rootfs.img.zst.part") {
                format!(
                    "Downloading {asset_name} (file {} of {parts_total})...",
                    idx + 1
                )
            } else {
                format!("Downloading {asset_name}...")
            };
            let Some(got_bytes) = stream_download_asset(
                url,
                &target_path,
                asset_name,
                completed_bytes,
                total_bundle_bytes.max(completed_bytes),
                idx,
                parts_total,
                &detail,
                cancel,
                tx,
            )?
            else {
                return Ok(false);
            };
            completed_bytes = completed_bytes.saturating_add(got_bytes);

            // Verify small files & individual parts right after download so bad transfers fail fast.
            if let Some(exp_hash) = crate::updater::parse_sha256_for_asset(&sums_text, asset_name) {
                let is_final_single = !is_multipart && asset_name.eq_ignore_ascii_case("rootfs.img.zst");
                let (v_start, v_end) = if is_final_single {
                    (0.88, 0.99)
                } else {
                    let f = 0.03
                        + (completed_bytes as f32
                            / total_bundle_bytes.max(completed_bytes).max(1) as f32)
                            * 0.85;
                    (f, f)
                };
                if !stream_sha256_verify(
                    &target_path,
                    &exp_hash,
                    asset_name,
                    v_start,
                    v_end,
                    idx + 1,
                    parts_total,
                    cancel,
                    tx,
                )? {
                    return Ok(false);
                }
            }
        }

        if is_multipart && asset_name.to_ascii_lowercase().starts_with("rootfs.img.zst.part") {
            part_paths.push(target_path);
        }
    }

    if is_multipart {
        let total_parts_bytes: u64 = part_paths
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let mut assembled: u64 = 0;
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let mut last_tick = Instant::now();
        let mut last_bytes: u64 = 0;
        let mut ema_bps = 0.0_f64;

        {
            let mut out = std::fs::File::create(&final_rootfs)?;
            for (pi, p_path) in part_paths.iter().enumerate() {
                let mut f = std::fs::File::open(p_path)?;
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        drop(out);
                        let _ = std::fs::remove_file(&final_rootfs);
                        return Ok(false);
                    }
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    assembled += n as u64;
                    let now = Instant::now();
                    let dt = now.duration_since(last_tick).as_secs_f64();
                    if dt >= 0.12 {
                        let inst = assembled.saturating_sub(last_bytes) as f64 / dt;
                        ema_bps = if ema_bps <= 0.0 {
                            inst
                        } else {
                            0.30 * inst + 0.70 * ema_bps
                        };
                        last_bytes = assembled;
                        last_tick = now;
                        let frac = if total_parts_bytes > 0 {
                            (assembled as f32 / total_parts_bytes as f32).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let eta = if ema_bps > 1024.0 && total_parts_bytes > assembled {
                            Some(((total_parts_bytes - assembled) as f64 / ema_bps).ceil() as u64)
                        } else {
                            None
                        };
                        let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
                            stage: BundleDlStage::Reassembling,
                            overall_frac: 0.88 + frac * 0.06,
                            downloaded_bytes: assembled,
                            total_bytes: total_parts_bytes,
                            speed_bps: ema_bps,
                            eta_secs: eta,
                            current_file: format!(
                                "Part {} of {}",
                                pi + 1,
                                part_paths.len()
                            ),
                            parts_done: parts_total,
                            parts_total,
                            detail: format!(
                                "Reassembling rootfs.img.zst (part {} of {})...",
                                pi + 1,
                                part_paths.len()
                            ),
                        }));
                    }
                }
            }
            out.flush()?;
        }

        for p_path in &part_paths {
            let _ = std::fs::remove_file(p_path);
        }

        if let Some(exp) = crate::updater::parse_sha256_for_asset(&sums_text, "rootfs.img.zst") {
            if !stream_sha256_verify(
                &final_rootfs,
                &exp,
                "rootfs.img.zst",
                0.94,
                0.99,
                parts_total,
                parts_total,
                cancel,
                tx,
            )? {
                return Ok(false);
            }
        }
    }

    let final_total = total_bundle_bytes.max(completed_bytes);
    let _ = tx.send(BundleDlEvent::Progress(BundleDlStats {
        stage: BundleDlStage::Ready,
        overall_frac: 1.0,
        downloaded_bytes: final_total,
        total_bytes: final_total,
        speed_bps: 0.0,
        eta_secs: Some(0),
        current_file: "rootfs.img.zst".to_string(),
        parts_done: parts_total,
        parts_total,
        detail: format!("{distro_id} persistent bundle verified and ready!"),
    }));
    let _ = tx.send(BundleDlEvent::Finished {
        dir: dest_dir.clone(),
        total_bytes: final_total,
        elapsed_secs: started.elapsed().as_secs_f64(),
    });
    Ok(true)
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

    #[test]
    fn format_helpers_display_clean_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KiB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024 + 512 * 1024 * 1024), "2.50 GiB");
        assert_eq!(format_speed(0.0), "--");
        assert_eq!(format_speed(850_000.0), "850 KB/s");
        assert_eq!(format_speed(42_600_000.0), "42.6 MB/s");
        assert_eq!(format_eta(0), "< 1s");
        assert_eq!(format_eta(28), "28s");
        assert_eq!(format_eta(134), "2m 14s");
        assert_eq!(format_eta(3905), "1h 05m");
    }

    #[test]
    fn plan_bundle_assets_prefers_multipart_when_present() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  rootfs.img.zst\n\
             {h}  winlux-manifest.json\n\
             {h}  winlux-grubx64.efi\n\
             {h}  rootfs.img.zst.part01\n\
             {h}  rootfs.img.zst.part00\n"
        );
        let (plan, is_mp) = plan_bundle_assets_from_sums(&sums).unwrap();
        assert!(is_mp);
        assert_eq!(
            plan,
            vec![
                "winlux-manifest.json",
                "winlux-grubx64.efi",
                "rootfs.img.zst.part00",
                "rootfs.img.zst.part01",
            ]
        );

        let single_sums = format!(
            "{h}  rootfs.img.zst\n\
             {h}  winlux-manifest.json\n\
             {h}  winlux-grubx64.efi\n"
        );
        let (plan2, is_mp2) = plan_bundle_assets_from_sums(&single_sums).unwrap();
        assert!(!is_mp2);
        assert_eq!(
            plan2,
            vec![
                "winlux-manifest.json",
                "winlux-grubx64.efi",
                "rootfs.img.zst",
            ]
        );
    }
}

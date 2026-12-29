use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../assets/icons/winlux.ico");
    println!("cargo:rerun-if-changed=../catalog/distros.json");
    println!("cargo:rerun-if-changed=../.git/HEAD");

    let git_sha = env::var("GITHUB_SHA")
        .ok()
        .map(|s| s.chars().take(7).collect::<String>())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short=7", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "dev".to_string());
    println!("cargo:rustc-env=WINLUX_GIT_SHA={git_sha}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let is_msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if is_msvc {
        println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
        println!("cargo:rustc-link-arg=/ENTRY:mainCRTStartup");
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let manifest_path = out_dir.join("winlux.manifest");
    let rc_path = out_dir.join("winlux.rc");
    let ico_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../assets/icons/winlux.ico");

    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="amd64" name="WinLux.Launcher" type="win32"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#;
    fs::write(&manifest_path, manifest).unwrap();

    // Put both icon AND requireAdministrator manifest into a single .res file so lld-link
    // never sees two conflicting resource objects.
    let mut rc = String::new();
    if ico_path.is_file() {
        rc.push_str(&format!(
            "1 ICON \"{}\"\n",
            ico_path.to_string_lossy().replace('\\', "/")
        ));
    }
    rc.push_str(&format!(
        "1 24 \"{}\"\n",
        manifest_path.to_string_lossy().replace('\\', "/")
    ));
    fs::write(&rc_path, rc).unwrap();

    let res_path = out_dir.join("winlux.res");
    let compiled = Command::new("rc.exe")
        .args(["/fo", &res_path.to_string_lossy(), &rc_path.to_string_lossy()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || Command::new("x86_64-w64-mingw32-windres")
            .args([
                &rc_path.to_string_lossy(),
                "-O",
                "coff",
                "-o",
                &res_path.to_string_lossy(),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if compiled {
        println!("cargo:rustc-link-arg={}", res_path.display());
    } else if is_msvc {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
        println!("cargo:warning=No Windows resource compiler found; embedded manifest via linker without icon.");
    }
}

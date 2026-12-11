//! Download the next portable release in the background and install it on exit.
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(windows)]
use std::process::Stdio;

const API: &str = "https://api.github.com/repos/Marco260104/Programming-with-anything/releases/latest";
const PREFIX: &str = "https://github.com/Marco260104/Programming-with-anything/releases/download/";
const MAX_BYTES: u64 = 200 * 1024 * 1024;

fn version(s: &str) -> Option<[u64; 3]> {
    let mut p = s.strip_prefix('v').unwrap_or(s).split('.');
    let v = [p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?];
    if p.next().is_some() { None } else { Some(v) }
}

fn asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("programming-with-anything.exe"),
        ("macos", "x86_64" | "aarch64") => Ok("Programming-with-anything-Portable-macOS-universal.zip"),
        ("linux", "x86_64") => Ok("programming-with-anything-linux-x64"),
        ("linux", "aarch64") => Ok("programming-with-anything-linux-arm64"),
        _ => Err("Automatic updates are unavailable for this platform.".into()),
    }
}

fn release_asset(release: &serde_json::Value, current: &str, name: &str) -> Result<Option<(String, String)>, String> {
    let tag = release["tag_name"].as_str().ok_or("Release has no version")?;
    let latest = version(tag).ok_or("Invalid release version")?;
    if latest <= version(current).ok_or("Invalid current version")? { return Ok(None); }
    let item = release["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == name)).ok_or("This release has no update for this platform")?;
    let url = item["browser_download_url"].as_str().ok_or("Missing download URL")?;
    let expected_url = format!("{PREFIX}{tag}/{name}");
    if url != expected_url { return Err("Unexpected update download URL".into()); }
    let hash = item["digest"].as_str().and_then(|s| s.strip_prefix("sha256:")).ok_or("Update has no SHA-256 digest")?;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Invalid update digest".into()); }
    let size = item["size"].as_u64().ok_or("Update has no size")?;
    if size == 0 || size > MAX_BYTES { return Err("Invalid update size".into()); }
    Ok(Some((url.into(), hash.to_ascii_lowercase())))
}

fn curl() -> Command {
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    c.args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https", "--tlsv1.2", "--max-time", "180", "--max-filesize", "209715200", "--user-agent", "programming-with-anything"]);
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}

fn hash(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new(); let mut buf = [0u8; 65536]; let mut total = 0u64;
    loop { let n = f.read(&mut buf).map_err(|e| e.to_string())?; if n == 0 { break; } total += n as u64; if total > MAX_BYTES { return Err("Update too large".into()); } h.update(&buf[..n]); }
    Ok(format!("{:x}", h.finalize()))
}

pub struct Staged { dir: tempfile::TempDir, replacement: PathBuf, target: PathBuf }

pub fn check() -> Result<Option<Staged>, String> {
    let name = asset()?;
    let output = curl().arg(API).output().map_err(|e| e.to_string())?;
    if !output.status.success() { return Err("Could not check for updates".into()); }
    let release: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let Some((url, expected)) = release_asset(&release, env!("CARGO_PKG_VERSION"), name)? else { return Ok(None); };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = if cfg!(target_os = "macos") {
        exe.parent().and_then(Path::parent).and_then(Path::parent).filter(|p| p.extension().is_some_and(|e| e == "app")).ok_or("Not running from an app bundle")?.to_path_buf()
    } else { exe };
    let parent = target.parent().ok_or("No application directory")?;
    let dir = tempfile::Builder::new().prefix(".pwa-update-").tempdir_in(parent).map_err(|e| format!("Application folder is not writable: {e}"))?;
    let download = dir.path().join(name);
    let result = curl().args(["--output"]).arg(&download).arg(url).output().map_err(|e| e.to_string())?;
    if !result.status.success() || hash(&download)? != expected { return Err("Update download failed verification".into()); }
    let replacement = if cfg!(target_os = "macos") {
        let status = Command::new("ditto").arg("-x").arg("-k").arg(&download).arg(dir.path()).status().map_err(|e| e.to_string())?;
        let app = dir.path().join("Programming with anything.app");
        if !status.success() || !Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&app).status().is_ok_and(|s| s.success()) { return Err("Update bundle verification failed".into()); }
        app
    } else { download };
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; if !cfg!(target_os = "macos") { std::fs::set_permissions(&replacement, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?; } }
    Ok(Some(Staged { dir, replacement, target }))
}

impl Staged {
    pub fn install(self) -> Result<(), String> {
        #[cfg(windows)] {
            let script = self.dir.path().join("install.ps1");
            std::fs::write(&script, r#"param($pidToWait,$source,$target,$dir)
Wait-Process -Id $pidToWait -ErrorAction SilentlyContinue
for ($i=0; $i -lt 30; $i++) {
  try { Move-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop; Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue; exit 0 } catch { Start-Sleep -Seconds 1 }
}
"#).map_err(|e| e.to_string())?;
            use std::os::windows::process::CommandExt;
            Command::new("powershell.exe").creation_flags(0x0800_0000).args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).arg(std::process::id().to_string()).arg(&self.replacement).arg(&self.target).arg(self.dir.path()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
            let _ = self.dir.keep();
        }
        #[cfg(not(windows))] {
            if cfg!(target_os = "macos") {
                let backup = self.dir.path().join("previous.app");
                std::fs::rename(&self.target, &backup).map_err(|e| e.to_string())?;
                if let Err(e) = std::fs::rename(&self.replacement, &self.target) { let _ = std::fs::rename(&backup, &self.target); return Err(e.to_string()); }
            } else { std::fs::rename(&self.replacement, &self.target).map_err(|e| e.to_string())?; }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn compares_versions_numerically() { assert!(version("v0.2.10") > version("0.2.9")); assert!(version("1.0.0-beta").is_none()); }
    #[test] fn checks_asset_origin_and_digest() {
        let name = "programming-with-anything.exe";
        let mut r = serde_json::json!({"tag_name":"v0.3.0", "assets":[{"name": name, "browser_download_url":format!("{PREFIX}v0.3.0/{name}"), "digest":format!("sha256:{}", "a".repeat(64)), "size":100}]});
        assert!(release_asset(&r, "0.2.3", name).unwrap().is_some());
        assert!(release_asset(&r, "0.3.0", name).unwrap().is_none());
        r["assets"][0]["browser_download_url"] = "https://evil.example/file".into();
        assert!(release_asset(&r, "0.2.3", name).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn replaces_executable_after_process_exit() {
        const KEY: &str = "PWA_UPDATER_TEST_DIRECTORY";
        if let Some(base) = std::env::var_os(KEY) {
            let base = PathBuf::from(base);
            let dir = tempfile::Builder::new().prefix("staged update ").tempdir_in(&base).unwrap();
            let replacement = dir.path().join("download.exe");
            std::fs::write(&replacement, b"new").unwrap();
            Staged { dir, replacement, target: base.join("test app.exe") }.install().unwrap();
            return;
        }
        let base = tempfile::Builder::new().prefix("pwa test ").tempdir().unwrap();
        let target = base.path().join("test app.exe");
        std::fs::write(&target, b"old").unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "updater::tests::replaces_executable_after_process_exit"])
            .env(KEY, base.path()).status().unwrap();
        assert!(status.success());
        for _ in 0..100 {
            if std::fs::read(&target).ok().as_deref() == Some(b"new") { return; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("The update helper did not replace the executable");
    }
}

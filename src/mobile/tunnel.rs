//! Finds or installs `cloudflared` and opens a temporary Cloudflare quick tunnel
//! (`*.trycloudflare.com`) to the local mobile server.
//!
//! The download comes only from Cloudflare's GitHub releases over HTTPS and is
//! accepted only when its SHA-256 matches the digest GitHub publishes for that
//! asset. The installed copy is re-hashed on every start, so a changed binary is
//! replaced instead of run.

use super::auth::hex;
use regex::Regex;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const RELEASE_API: &str = "https://api.github.com/repos/cloudflare/cloudflared/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/cloudflare/cloudflared/releases/download/";

#[cfg(windows)]
const BINARY: &str = "cloudflared.exe";
#[cfg(not(windows))]
const BINARY: &str = "cloudflared";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Checking,
    Downloading,
    Verifying,
    Starting,
    Connecting,
    Publishing,
}

fn hidden(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

/// Release asset for this computer, and whether it is a `.tgz` to unpack.
fn asset_name() -> Result<(&'static str, bool), String> {
    let arch = std::env::consts::ARCH;
    Ok(match (std::env::consts::OS, arch) {
        ("windows", "x86") => ("cloudflared-windows-386.exe", false),
        // Windows on ARM runs the x64 build through emulation.
        ("windows", _) => ("cloudflared-windows-amd64.exe", false),
        ("macos", "aarch64") => ("cloudflared-darwin-arm64.tgz", true),
        ("macos", _) => ("cloudflared-darwin-amd64.tgz", true),
        ("linux", "x86_64") => ("cloudflared-linux-amd64", false),
        ("linux", "aarch64") => ("cloudflared-linux-arm64", false),
        ("linux", "arm") => ("cloudflared-linux-arm", false),
        ("linux", "x86") => ("cloudflared-linux-386", false),
        (os, arch) => return Err(format!("cloudflared is not published for {os}/{arch}.")),
    })
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

fn works(program: &Path) -> bool {
    hidden(Command::new(program).arg("--version"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn curl() -> Command {
    // Windows 10 and 11 ship curl.exe; macOS and Linux have curl.
    let mut command = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    command.args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--tlsv1.2", "--max-time", "600"]);
    hidden(&mut command);
    command
}

/// The SHA-256 GitHub lists for `asset` in the release JSON: the `digest` field,
/// or the "name: hash" line Cloudflare writes in the release notes.
fn published_digest(release: &serde_json::Value, asset: &str) -> Option<(String, String)> {
    let entry = release["assets"].as_array()?.iter().find(|a| a["name"] == asset)?;
    let url = entry["browser_download_url"].as_str()?.to_owned();
    let from_field = entry["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_owned);
    let from_notes = release["body"].as_str().and_then(|body| {
        body.lines().find_map(|line| {
            let (name, hash) = line.trim().split_once(':')?;
            (name.trim() == asset).then(|| hash.trim().to_owned())
        })
    });
    let digest = from_field.or(from_notes)?.to_ascii_lowercase();
    (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())).then_some((url, digest))
}

/// `cloudflared` on the PATH, or the verified copy in `dir`, installing it there
/// when it is missing or changed.
pub fn ensure(dir: &Path, progress: &dyn Fn(Stage)) -> Result<PathBuf, String> {
    progress(Stage::Checking);
    let installed = dir.join(BINARY);
    let stamp = dir.join("cloudflared.sha256");
    if let Ok(expected) = std::fs::read_to_string(&stamp)
        && installed.is_file()
        && hash_file(&installed).is_ok_and(|h| h == expected.trim())
        && works(&installed)
    {
        return Ok(installed);
    }
    if works(Path::new("cloudflared")) {
        return Ok(PathBuf::from("cloudflared"));
    }

    progress(Stage::Downloading);
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let (asset, packed) = asset_name()?;
    let release = curl()
        .args(["--header", "Accept: application/vnd.github+json", "--header", "User-Agent: programming-with-anything", RELEASE_API])
        .output()
        .map_err(|e| format!("curl is not available: {e}"))?;
    if !release.status.success() {
        return Err(format!("Could not read the cloudflared release: {}", String::from_utf8_lossy(&release.stderr).trim()));
    }
    let release: serde_json::Value =
        serde_json::from_slice(&release.stdout).map_err(|e| format!("Unexpected release data: {e}"))?;
    let (url, digest) = published_digest(&release, asset)
        .ok_or_else(|| format!("The release does not list a SHA-256 for {asset}; nothing was installed."))?;
    if !url.starts_with(DOWNLOAD_PREFIX) {
        return Err("The release points outside Cloudflare's GitHub releases; nothing was installed.".into());
    }
    let partial = dir.join(format!("{asset}.part"));
    let _ = std::fs::remove_file(&partial);
    let download = curl()
        .args(["--header", "User-Agent: programming-with-anything", "--output"])
        .arg(&partial)
        .arg(&url)
        .output()
        .map_err(|e| format!("curl is not available: {e}"))?;
    if !download.status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("Download failed: {}", String::from_utf8_lossy(&download.stderr).trim()));
    }

    progress(Stage::Verifying);
    let actual = hash_file(&partial).map_err(|e| e.to_string())?;
    if actual != digest {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("SHA-256 mismatch for {asset} (expected {digest}, got {actual}). The file was deleted."));
    }
    let _ = std::fs::remove_file(&installed);
    if packed {
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(&partial)
            .arg("-C")
            .arg(dir)
            .arg("cloudflared")
            .status()
            .map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&partial);
        if !status.success() {
            return Err("Could not unpack cloudflared.".into());
        }
    } else {
        std::fs::rename(&partial, &installed).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&installed, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let final_hash = hash_file(&installed).map_err(|e| e.to_string())?;
    std::fs::write(&stamp, &final_hash).map_err(|e| e.to_string())?;
    if !works(&installed) {
        return Err("cloudflared was installed but does not start on this computer.".into());
    }
    Ok(installed)
}

fn quick_curl() -> Command {
    let mut command = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    command.args(["--fail", "--silent", "--proto", "=https", "--tlsv1.2", "--max-time", "8"]).stdin(Stdio::null()).stderr(Stdio::null());
    hidden(&mut command);
    command
}

/// The first IPv4 address public DNS has for `host`, asked over HTTPS.
fn public_address(host: &str) -> Option<String> {
    let output = quick_curl()
        .args(["--header", "accept: application/dns-json"])
        .arg(format!("https://cloudflare-dns.com/dns-query?name={host}&type=A"))
        .output()
        .ok()?;
    first_a_record(&String::from_utf8_lossy(&output.stdout))
}

fn first_a_record(json: &str) -> Option<String> {
    let reply: serde_json::Value = serde_json::from_str(json).ok()?;
    reply["Answer"].as_array()?.iter().find(|a| a["type"] == 1).and_then(|a| a["data"].as_str()).map(str::to_owned)
}

/// Whether the tunnel serves the site at `ip`, without a local DNS lookup.
fn fetches(host: &str, ip: &str) -> bool {
    quick_curl()
        .args(["--output", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--resolve"])
        .arg(format!("{host}:443:{ip}"))
        .arg(format!("https://{host}/manifest.webmanifest"))
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Processes as `(pid, executable path)`, for this app's binary name and cloudflared's.
fn processes(app_name: &str) -> Vec<(u32, String)> {
    #[cfg(windows)]
    let output = {
        let filter = format!("Name='{BINARY}' OR Name='{}'", app_name.replace('\'', ""));
        hidden(Command::new("powershell.exe").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("Get-CimInstance Win32_Process -Filter \"{filter}\" | ForEach-Object {{ \"$($_.ProcessId)|$($_.ExecutablePath)\" }}"),
        ]))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    };
    #[cfg(not(windows))]
    let output = {
        let _ = app_name;
        Command::new("ps").args(["-eo", "pid=,args="]).stdin(Stdio::null()).stderr(Stdio::null()).output()
    };
    let Ok(output) = output else { return Vec::new() };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let (pid, rest) = if cfg!(windows) { line.split_once('|')? } else { line.split_once(' ')? };
            // On Unix `args` is the command line; its first word is the program.
            let path = if cfg!(windows) { rest.trim() } else { rest.trim().split(' ').next()? };
            Some((pid.trim().parse().ok()?, path.to_owned()))
        })
        .collect()
}

/// Which of `processes` to stop: the cloudflared copies installed in `tools` that
/// are left from an earlier run. Nothing when another window of the app is
/// open, since those tunnels may be its own.
fn orphans(processes: &[(u32, String)], tools: &Path, app_name: &str, own_pid: u32) -> Vec<u32> {
    let file_name = |path: &str| Path::new(path).file_name().map(|n| n.to_string_lossy().to_lowercase());
    let another_window = processes
        .iter()
        .any(|(pid, path)| *pid != own_pid && file_name(path).as_deref() == Some(app_name.to_lowercase().as_str()));
    if another_window {
        return Vec::new();
    }
    let ours = tools.join(BINARY);
    let same = |path: &str| {
        if cfg!(windows) { path.eq_ignore_ascii_case(&ours.to_string_lossy()) } else { Path::new(path) == ours }
    };
    processes.iter().filter(|(_, path)| same(path)).map(|(pid, _)| *pid).collect()
}

/// Stop tunnels left running when the app was closed by force (a crash or the
/// task manager), so none stays open in the background. Run once at startup.
pub fn sweep_orphans(tools: &Path) -> usize {
    let Some(app_name) = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return 0;
    };
    if !tools.join(BINARY).exists() {
        return 0;
    }
    let found = orphans(&processes(&app_name), tools, &app_name, std::process::id());
    for pid in &found {
        let mut command = if cfg!(windows) { Command::new("taskkill") } else { Command::new("kill") };
        if cfg!(windows) {
            command.args(["/PID", &pid.to_string(), "/F"]);
        } else {
            command.arg(pid.to_string());
        }
        let _ = hidden(&mut command).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    found.len()
}

/// A running quick tunnel. Dropping it stops `cloudflared`.
pub struct Tunnel {
    child: Child,
    pub url: String,
    /// Set once cloudflared reports a registered connection to Cloudflare's edge.
    registered: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Tunnel {
    /// Open a quick tunnel, retrying when Cloudflare is briefly rate limiting
    /// new quick tunnels (HTTP 429), which happens after several in a row.
    pub fn open(program: &Path, port: u16) -> Result<Self, String> {
        let mut last = String::new();
        for (attempt, wait) in [0u64, 6, 15].into_iter().enumerate() {
            std::thread::sleep(Duration::from_secs(wait));
            match Self::open_once(program, port) {
                Ok(tunnel) => return Ok(tunnel),
                Err(error) if error.contains("status 429") || error.contains("provisioning failed") => {
                    last = error;
                    if attempt == 2 {
                        break;
                    }
                }
                Err(error) => return Err(error),
            }
        }
        if last.contains("429") {
            Err("Cloudflare is limiting new quick tunnels from this network right now (HTTP 429). Wait a minute and try again.".into())
        } else {
            Err(last)
        }
    }

    fn open_once(program: &Path, port: u16) -> Result<Self, String> {
        let mut child = hidden(
            Command::new(program)
                .args(["tunnel", "--no-autoupdate", "--loglevel", "info", "--url"])
                .arg(format!("http://127.0.0.1:{port}")),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start cloudflared: {e}"))?;
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();
        let registered = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = registered.clone();
        std::thread::spawn(move || {
            let pattern = Regex::new(r"https://[a-z0-9-]+\.trycloudflare\.com").expect("valid pattern");
            let mut sent = false;
            let mut log = Vec::new();
            // Keep reading after the URL so cloudflared never blocks on a full pipe.
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if line.contains("Registered tunnel connection") {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if !sent {
                    if let Some(found) = pattern.find(&line) {
                        let _ = tx.send(Ok(found.as_str().to_owned()));
                        sent = true;
                    } else if log.len() < 40 {
                        log.push(line);
                    }
                }
            }
            if !sent {
                let tail = log.iter().rev().take(4).rev().cloned().collect::<Vec<_>>().join("\n");
                let _ = tx.send(Err(format!("cloudflared stopped before the tunnel was ready.\n{tail}")));
            }
        });
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(Ok(url)) => Ok(Self { child, url, registered }),
            Ok(Err(error)) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                Err("Cloudflare did not open the tunnel within 60 seconds. Check the internet connection.".into())
            }
        }
    }

    /// Wait until the link answers from the internet. Cloudflare prints the
    /// address a few seconds before its DNS record exists; a phone that opens it
    /// that early gets "not found", and the network's resolver then remembers
    /// that answer. So the name is looked up over Cloudflare's DNS-over-HTTPS
    /// (never through this computer's resolver, which would cache the miss) and
    /// the page is fetched through the tunnel at that address. Gives up after
    /// 90 seconds and returns false, leaving the tunnel open.
    pub fn wait_until_public(&mut self, still_wanted: &dyn Fn() -> bool) -> bool {
        let Some(host) = self.url.strip_prefix("https://").map(str::to_owned) else { return false };
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        // Asking DNS before the edge has the tunnel only earns a cached "not found".
        while !self.registered.load(std::sync::atomic::Ordering::Relaxed) {
            if std::time::Instant::now() >= deadline || !still_wanted() || !self.running() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        std::thread::sleep(Duration::from_secs(2));
        while std::time::Instant::now() < deadline && still_wanted() && self.running() {
            if let Some(ip) = public_address(&host) {
                if fetches(&host, &ip) {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        false
    }

    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobile::auth::sha256;

    #[test]
    fn only_this_apps_leftover_tunnels_are_stopped() {
        let tools = Path::new(if cfg!(windows) { r"C:\data\tools" } else { "/data/tools" });
        let ours = tools.join(BINARY).to_string_lossy().into_owned();
        let app = if cfg!(windows) { r"C:\apps\programming-with-anything.exe" } else { "/apps/programming-with-anything" };
        let name = Path::new(app).file_name().unwrap().to_string_lossy().into_owned();
        let other = if cfg!(windows) { r"C:\other\cloudflared.exe" } else { "/usr/bin/cloudflared" };
        let list = vec![(10, app.to_owned()), (20, ours.clone()), (30, other.to_owned())];
        // Only this window is open: its leftover tunnel goes, someone else's stays.
        assert_eq!(orphans(&list, tools, &name, 10), vec![20]);
        // Another window is open: nothing is touched.
        let mut two = list.clone();
        two.push((11, app.to_owned()));
        assert!(orphans(&two, tools, &name, 10).is_empty());
    }

    #[test]
    fn digest_comes_from_the_field_or_the_notes() {
        let hash = "a".repeat(64);
        let release = serde_json::json!({
            "body": format!("SHA256 Checksums:\n```\ncloudflared-linux-amd64: {hash}\n```"),
            "assets": [
                {"name": "cloudflared-windows-amd64.exe", "digest": format!("sha256:{}", "B".repeat(64)),
                 "browser_download_url": "https://github.com/cloudflare/cloudflared/releases/download/1/cloudflared-windows-amd64.exe"},
                {"name": "cloudflared-linux-amd64",
                 "browser_download_url": "https://github.com/cloudflare/cloudflared/releases/download/1/cloudflared-linux-amd64"}
            ]
        });
        assert_eq!(published_digest(&release, "cloudflared-windows-amd64.exe").unwrap().1, "b".repeat(64));
        assert_eq!(published_digest(&release, "cloudflared-linux-amd64").unwrap().1, hash);
        assert!(published_digest(&release, "cloudflared-darwin-arm64.tgz").is_none());
    }

    #[test]
    fn dns_answers_give_the_first_ipv4_address() {
        let reply = r#"{"Status":0,"Answer":[{"name":"a.trycloudflare.com","type":5,"data":"x"},{"name":"a.trycloudflare.com","type":1,"TTL":300,"data":"104.16.230.132"}]}"#;
        assert_eq!(first_a_record(reply).as_deref(), Some("104.16.230.132"));
        assert_eq!(first_a_record(r#"{"Status":3}"#), None);
        assert_eq!(first_a_record("not json"), None);
    }

    #[test]
    fn short_or_bad_digests_are_refused() {
        let release = serde_json::json!({"assets": [{"name": "x", "digest": "sha256:1234", "browser_download_url": "u"}]});
        assert!(published_digest(&release, "x").is_none());
        assert_eq!(sha256(&[b"abc"]).len(), 32);
    }
}

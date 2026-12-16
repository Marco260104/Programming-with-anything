use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Lookup {
    pub serial: String,
    pub user: u32,
    pub resource: String,
}

fn identifier(value: &str, extra: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && (value.as_bytes()[0].is_ascii_alphanumeric() || value.starts_with('_'))
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.contains(&byte))
}

fn arguments(lookup: &Lookup, package: &str) -> Result<Vec<String>, String> {
    if !identifier(&lookup.serial, b".:_-") || lookup.user > i32::MAX as u32 {
        return Err("Expected an ADB serial and a nonnegative Android user ID".into());
    }
    let (kind, name) = lookup
        .resource
        .split_once('/')
        .ok_or("Expected a resource in type/name form")?;
    if !identifier(package, b"._") || !identifier(kind, b"_") || !identifier(name, b"._") {
        return Err("Invalid Android package or resource name".into());
    }
    let mut args = [
        "-s",
        &lookup.serial,
        "shell",
        "cmd",
        "overlay",
        "lookup",
        "--user",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    args.extend([
        lookup.user.to_string(),
        package.to_owned(),
        format!("{package}:{kind}/{name}"),
    ]);
    Ok(args)
}

fn adb() -> Result<PathBuf, String> {
    let file = if cfg!(windows) { "adb.exe" } else { "adb" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(file))
        .find(|path| path.is_file())
        .ok_or_else(|| "Android Platform Tools (adb) are required on the host PATH".into())
}

fn capture(args: &[String]) -> Result<String, String> {
    const MAX_OUTPUT: u64 = 32 * 1024;
    const TIMEOUT: Duration = Duration::from_secs(10);
    let executable = adb()?;
    let (reader, writer) = std::io::pipe().map_err(|error| error.to_string())?;
    let stderr = writer.try_clone().map_err(|error| error.to_string())?;
    let mut command = Command::new(&executable);
    command
        .args(args)
        .current_dir(executable.parent().ok_or("Invalid ADB path")?)
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::from(stderr));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Cannot start ADB: {error}"))?;
    drop(command);
    let started = Instant::now();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = reader
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = send.send(result);
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(25))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.err().map_or_else(
                    || "Android resource lookup timed out".into(),
                    |error| error.to_string(),
                ));
            }
        }
    };
    let bytes = receive
        .recv_timeout(TIMEOUT.saturating_sub(started.elapsed()))
        .map_err(|_| "Timed out waiting for ADB output")?
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err("ADB resource output exceeds 32 KiB".into());
    }
    let output = String::from_utf8_lossy(&bytes);
    if !status.success() {
        return Err(format!(
            "Android resource lookup failed: {}",
            output.trim_end()
        ));
    }
    Ok(output.trim_end_matches(['\r', '\n']).to_owned())
}

pub(crate) fn inspect(path: &Path, display: &str, lookup: &Lookup) -> Result<String, String> {
    let package = super::formats::apk_package(path)?;
    let args = arguments(lookup, &package)?;
    let output = capture(&args)?;
    serde_json::to_string_pretty(&json!({
        "path": display, "analysis": "Android runtime resource lookup", "package": package,
        "device_serial": lookup.serial, "android_user": lookup.user, "resource": lookup.resource, "command_output": output,
        "scope": "Output of Android overlay lookup for the selected device and user at capture time. The installed package is identified by name. Installed APK identity, app-specific overrides and runtime resource IDs are unverified."
    })).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_one_explicit_resource_and_rejects_shell_syntax() {
        let mut lookup = Lookup {
            serial: "emulator-5554".into(),
            user: 10,
            resource: "string/app_name".into(),
        };
        assert_eq!(
            arguments(&lookup, "org.example.notes").unwrap(),
            [
                "-s",
                "emulator-5554",
                "shell",
                "cmd",
                "overlay",
                "lookup",
                "--user",
                "10",
                "org.example.notes",
                "org.example.notes:string/app_name",
            ]
        );
        lookup.resource = "string/app_name;id".into();
        assert!(arguments(&lookup, "org.example.notes").is_err());
        lookup.resource = "string/app_name".into();
        assert!(arguments(&lookup, "org.example notes").is_err());
        lookup.serial = "--help".into();
        assert!(arguments(&lookup, "org.example.notes").is_err());
    }
}

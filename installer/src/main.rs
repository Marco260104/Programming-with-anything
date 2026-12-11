#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Per-user installer for Programming with anything. No administrator rights:
//! installs to %LOCALAPPDATA%\Programs, adds Start menu and desktop shortcuts and an
//! entry in Settings → Apps. Run with --uninstall (the copied uninstall.exe does)
//! to remove it; chats in %APPDATA% are kept. --silent skips every dialog.
//! Copyright 2026 Programming with anything contributors. Apache-2.0.

use std::path::{Path, PathBuf};
use std::process::Command;

const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.exe"));
const LICENSE: &str = include_str!("../../LICENSE");
const NOTICE: &str = include_str!("../../NOTICE");
const THIRD_PARTY: &str = include_str!("../../THIRD-PARTY-NOTICES.txt");

const NAME: &str = "Programming with anything";
const FOLDER: &str = "Programming-with-anything";
const EXE: &str = "programming-with-anything.exe";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Programming-with-anything";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
mod dialog {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    fn show(text: &str, kind: u32) -> i32 {
        let (text, caption) = (wide(text), wide(super::NAME));
        // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
        unsafe { MessageBoxW(0, text.as_ptr(), caption.as_ptr(), kind) }
    }

    /// Yes/No question; true for Yes.
    pub fn ask(text: &str) -> bool {
        const MB_YESNO: u32 = 0x4;
        const MB_ICONQUESTION: u32 = 0x20;
        show(text, MB_YESNO | MB_ICONQUESTION) == 6
    }

    pub fn info(text: &str) {
        show(text, 0x40);
    }

    pub fn error(text: &str) {
        show(text, 0x10);
    }
}

fn spanish() -> bool {
    std::env::var("LANG").map(|l| l.starts_with("es")).unwrap_or(false) || user_locale_is_spanish()
}

#[cfg(windows)]
fn user_locale_is_spanish() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: takes no arguments and only returns a language id.
    let lang = unsafe { GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x0a
}

fn t(es: &'static str, en: &'static str) -> &'static str {
    if spanish() { es } else { en }
}

fn env_dir(name: &str) -> Result<PathBuf, String> {
    std::env::var_os(name).map(PathBuf::from).ok_or_else(|| format!("{name} is not set"))
}

fn install_dir() -> Result<PathBuf, String> {
    Ok(env_dir("LOCALAPPDATA")?.join("Programs").join(FOLDER))
}

fn shortcuts() -> Result<[PathBuf; 2], String> {
    let start = env_dir("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs").join(format!("{NAME}.lnk"));
    let desktop = env_dir("USERPROFILE")?.join("Desktop").join(format!("{NAME}.lnk"));
    Ok([start, desktop])
}

fn hidden(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn stop_running_app() {
    let _ = hidden("taskkill.exe").args(["/IM", EXE, "/F"]).output();
    std::thread::sleep(std::time::Duration::from_millis(400));
}

fn powershell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "''"))
}

fn create_shortcut(link: &Path, target: &Path, dir: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({});$s.TargetPath={};$s.WorkingDirectory={};$s.IconLocation={};$s.Description='{NAME}';$s.Save()",
        powershell_quote(link),
        powershell_quote(target),
        powershell_quote(dir),
        powershell_quote(target)
    );
    let output = hidden("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn reg_add(name: &str, kind: &str, value: &str) -> Result<(), String> {
    let output = hidden("reg.exe")
        .args(["add", KEY, "/v", name, "/t", kind, "/d", value, "/f"])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() { Ok(()) } else { Err(format!("reg add {name} failed")) }
}

fn install(silent: bool) -> Result<PathBuf, String> {
    if APP.is_empty() {
        return Err("This installer was built without the application. Run scripts/build-installer.ps1.".into());
    }
    let dir = install_dir()?;
    if !silent
        && !dialog::ask(&format!(
            "{}\n\n{}",
            t("¿Instalar Programming with anything", "Install Programming with anything"),
            format!("{VERSION} → {}?", dir.display())
        ))
    {
        std::process::exit(0);
    }
    stop_running_app();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(EXE);
    std::fs::write(&target, APP).map_err(|e| format!("{}: {e}", target.display()))?;
    for (name, text) in [("LICENSE.txt", LICENSE), ("NOTICE.txt", NOTICE), ("THIRD-PARTY-NOTICES.txt", THIRD_PARTY)] {
        std::fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    let uninstaller = dir.join("uninstall.exe");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me != uninstaller {
        std::fs::copy(&me, &uninstaller).map_err(|e| e.to_string())?;
    }
    for link in shortcuts()? {
        create_shortcut(&link, &target, &dir)?;
    }
    let size_kb = (APP.len() + THIRD_PARTY.len() + me.metadata().map(|m| m.len() as usize).unwrap_or(0)) / 1024;
    reg_add("DisplayName", "REG_SZ", NAME)?;
    reg_add("DisplayVersion", "REG_SZ", VERSION)?;
    reg_add("Publisher", "REG_SZ", "Programming with anything contributors")?;
    reg_add("DisplayIcon", "REG_SZ", &target.display().to_string())?;
    reg_add("InstallLocation", "REG_SZ", &dir.display().to_string())?;
    reg_add("UninstallString", "REG_SZ", &format!("\"{}\" --uninstall", uninstaller.display()))?;
    reg_add("QuietUninstallString", "REG_SZ", &format!("\"{}\" --uninstall --silent", uninstaller.display()))?;
    reg_add("URLInfoAbout", "REG_SZ", "https://github.com/Marco260104/Programming-with-anything")?;
    reg_add("EstimatedSize", "REG_DWORD", &size_kb.to_string())?;
    reg_add("NoModify", "REG_DWORD", "1")?;
    reg_add("NoRepair", "REG_DWORD", "1")?;
    Ok(target)
}

fn uninstall(silent: bool) -> Result<(), String> {
    let dir = install_dir()?;
    if !silent
        && !dialog::ask(t(
            "¿Desinstalar Programming with anything?\n\nTus proyectos y chats guardados se conservan.",
            "Uninstall Programming with anything?\n\nYour saved projects and chats are kept.",
        ))
    {
        std::process::exit(0);
    }
    stop_running_app();
    for link in shortcuts()? {
        let _ = std::fs::remove_file(link);
    }
    let _ = hidden("reg.exe").args(["delete", KEY, "/f"]).output();
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.path() != me {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    // The running uninstaller cannot delete itself; a detached shell removes the folder.
    if me.starts_with(&dir) {
        let mut command = hidden("cmd.exe");
        command.current_dir(std::env::temp_dir()).arg("/C");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Passed verbatim: cmd.exe does not understand Rust's \" argument escaping.
            command.raw_arg(format!("\"ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"{}\"\"", dir.display()));
        }
        let _ = command.spawn();
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let silent = args.iter().any(|a| a == "--silent" || a.eq_ignore_ascii_case("/S"));
    let removing = args.iter().any(|a| a == "--uninstall")
        || std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.eq_ignore_ascii_case("uninstall.exe")))
            .unwrap_or(false);
    if removing {
        match uninstall(silent) {
            Ok(()) if !silent => dialog::info(t("Programming with anything se desinstaló.", "Programming with anything was uninstalled.")),
            Ok(()) => {}
            Err(error) => {
                if !silent {
                    dialog::error(&error);
                }
                std::process::exit(1);
            }
        }
        return;
    }
    match install(silent) {
        Ok(target) => {
            if !silent {
                let _ = Command::new(&target).current_dir(target.parent().unwrap_or(Path::new("."))).spawn();
            }
        }
        Err(error) => {
            if !silent {
                dialog::error(&format!("{}\n\n{error}", t("No se pudo instalar.", "Installation failed.")));
            }
            std::process::exit(1);
        }
    }
}

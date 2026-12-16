use std::path::Path;

#[cfg(not(windows))]
pub(crate) fn inspect(_: &Path, _: &str, _: u32) -> Result<String, String> {
    Err("Runtime module snapshots are available on Windows hosts.".into())
}

#[cfg(windows)]
pub(crate) fn inspect(path: &Path, display: &str, pid: u32) -> Result<String, String> {
    use serde_json::json;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{
        ERROR_BAD_LENGTH, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    const MAX_MODULES: usize = 256;
    if pid == 0 || !path.is_file() {
        return Err(
            "Select a running executable from the project and provide its nonzero PID.".into(),
        );
    }

    // Keep the process handle alive throughout the snapshot to retain its identity.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(format!(
            "Cannot open process {pid}: {}",
            io::Error::last_os_error()
        ));
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut image = vec![0u16; 32_768];
    let mut length = image.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, image.as_mut_ptr(), &mut length)
    } == 0
    {
        return Err(format!(
            "Cannot identify process {pid}: {}",
            io::Error::last_os_error()
        ));
    }
    let image_path = std::ffi::OsString::from_wide(&image[..length as usize]);
    let actual = std::fs::canonicalize(image_path)
        .map_err(|_| "Cannot resolve the running executable path")?;
    let expected =
        std::fs::canonicalize(path).map_err(|_| "Cannot resolve the project executable path")?;
    if actual != expected {
        return Err("PID executable does not match the selected project file.".into());
    }

    let mut attempts = 0;
    let snapshot = loop {
        let handle =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
        if handle != INVALID_HANDLE_VALUE {
            break unsafe { OwnedHandle::from_raw_handle(handle) };
        }
        let error = io::Error::last_os_error();
        attempts += 1;
        if attempts == 3 || error.raw_os_error() != Some(ERROR_BAD_LENGTH as i32) {
            return Err(format!("Cannot capture modules for process {pid}: {error}"));
        }
    };
    let mut entry = MODULEENTRY32W {
        dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
        ..Default::default()
    };
    let handle = snapshot.as_raw_handle();
    if unsafe { Module32FirstW(handle, &mut entry) } == 0 {
        return Err(format!(
            "Cannot read the module snapshot: {}",
            io::Error::last_os_error()
        ));
    }
    let mut modules = Vec::new();
    let truncated = loop {
        let end = entry
            .szModule
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(entry.szModule.len());
        modules.push(json!({"name": String::from_utf16_lossy(&entry.szModule[..end]), "image_size_bytes": entry.modBaseSize}));
        if unsafe { Module32NextW(handle, &mut entry) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                break false;
            }
            return Err(format!("Cannot finish the module snapshot: {error}"));
        }
        if modules.len() == MAX_MODULES {
            break true;
        }
    };
    serde_json::to_string_pretty(&json!({
        "path": display,
        "analysis": "Windows runtime module snapshot",
        "pid": pid,
        "modules": modules,
        "truncated": truncated,
        "scope": "Point-in-time Windows loader inventory. Data-file loads are outside Tool Help coverage. Calls, execution paths and resource values are unobserved."
    })).map_err(|error| error.to_string())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn chat_captures_windows_loader_inventory_for_matching_project_executable() {
        let current = std::env::current_exe().unwrap();
        let pid = std::process::id();
        let name = current.file_name().unwrap().to_str().unwrap();
        let request = format!("@rea \"/workspace/{name}\" /runtime {pid}");
        let action = crate::actions::rea_initial_action(&request).unwrap();
        let (ok, output) = crate::flow::run_step(current.parent().unwrap(), &action);
        assert!(ok, "{output}");
        let report: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["pid"], pid);
        assert!(report["modules"].as_array().unwrap().iter().any(|module| {
            module["name"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("kernel32.dll"))
        }));
        assert!(crate::rea::method_view::preview("inspect_binary", &output).is_some());

        let other = tempfile::tempdir().unwrap();
        let fake = other.path().join(name);
        std::fs::write(&fake, b"").unwrap();
        assert!(
            inspect(&fake, "/workspace/test.exe", pid)
                .unwrap_err()
                .contains("does not match")
        );
    }
}

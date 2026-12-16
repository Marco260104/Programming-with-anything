use super::{MethodChoice, Workspace};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};

fn program(exec: &str) -> Option<&str> {
    let exec = exec.trim();
    let first = if let Some(quoted) = exec.strip_prefix('"') {
        let (name, tail) = quoted.split_once('"')?;
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return None;
        }
        name
    } else {
        exec.split_whitespace().next()?
    };
    if first.is_empty()
        || first.contains(['%', '$', '\\', '"', '\'', '=', ';', '|', '&', '`', '~'])
        || first.chars().any(char::is_control)
        || first.split('/').any(|c| c == "..")
    {
        return None;
    }
    Some(first)
}

fn candidate(ws: &Workspace, path: &Path, name: &str) -> Option<String> {
    let leaf = name.rsplit('/').next()?;
    if matches!(
        leaf,
        "env"
            | "sh"
            | "bash"
            | "dash"
            | "zsh"
            | "flatpak"
            | "snap"
            | "python"
            | "python3"
            | "node"
            | "java"
    ) {
        return None;
    }
    let folder = ws.display(path.parent()?);
    let root = folder
        .strip_suffix("/usr/share/applications")
        .unwrap_or(&folder);
    let paths = if name.starts_with('/') {
        vec![format!("{root}{name}")]
    } else if name.contains('/') {
        return None;
    } else {
        vec![
            format!("{root}/usr/bin/{name}"),
            format!("{root}/bin/{name}"),
            format!("{root}/{name}"),
        ]
    };
    let mut found = None;
    for option in paths {
        let Ok(file) = ws.resolve(&option) else {
            continue;
        };
        if !file.is_file() || file == path {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(ws.display(&file));
    }
    found
}

pub(super) fn inspect(ws: &Workspace, path: &Path) -> Result<String, String> {
    const LIMIT: u64 = 64 * 1024;
    if !path.is_file() {
        return Err("Expected a regular desktop entry".into());
    }
    let mut text = String::new();
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    if text.len() > LIMIT as usize {
        return Err("Desktop entry exceeds 64 KiB".into());
    }
    let mut entry = json!({});
    let mut active = false;
    let mut seen = false;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            active = line == "[Desktop Entry]";
            if active && seen {
                return Err("Duplicate Desktop Entry group".into());
            }
            seen |= active;
            continue;
        }
        if !active || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !matches!(
            key,
            "Type"
                | "Name"
                | "Name[es]"
                | "GenericName"
                | "Categories"
                | "Terminal"
                | "DBusActivatable"
                | "Exec"
        ) {
            continue;
        }
        if entry.get(key).is_some() || value.len() > 2048 || value.chars().any(char::is_control) {
            return Err("Invalid or duplicate desktop entry field".into());
        }
        entry[key] = json!(value.trim());
    }
    if entry["Type"] != "Application" || entry["Name"].as_str().is_none_or(str::is_empty) {
        return Err("Expected a named Desktop Entry application".into());
    }
    let exec = entry.as_object_mut().unwrap().remove("Exec");
    let name = exec.as_ref().and_then(Value::as_str).and_then(program);
    let target = name.and_then(|s| candidate(ws, path, s));
    Ok(json!({"format":"Linux desktop entry","path":ws.display(path),"desktop_entry":entry,
        "program":name,"local_candidate":target,
        "scope":"Static launcher metadata. Arguments omitted. Local file candidates do not establish runtime resolution."}).to_string())
}

pub(super) fn choice(content: &str) -> Option<MethodChoice> {
    let report: Value = serde_json::from_str(content).ok()?;
    if report["format"] != "Linux desktop entry" {
        return None;
    }
    let path = report["local_candidate"].as_str()?;
    let label = path.strip_prefix("/workspace/")?;
    if path.len() > 1024
        || path.contains(['"', '\\'])
        || path.chars().any(char::is_control)
        || label.split('/').any(|s| matches!(s, "" | "." | ".."))
    {
        return None;
    }
    Some(MethodChoice {
        kind: "bundle_executable",
        label: label.into(),
        command: format!("@rea \"{path}\" "),
    })
}

#[test]
fn desktop_entry_to_elf_ignores_arguments_and_action_groups() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let file = root.join("Notes.AppDir/usr/share/applications/notes.desktop");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let bin = root.join("Notes.AppDir/usr/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut elf = [0u8; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[18] = 62;
    std::fs::write(bin.join("My Notes"), elf).unwrap();
    let run = |s: &str| super::super::flow::run_step(root, &super::rea_initial_action(s).unwrap());
    let request = "@rea /workspace/Notes.AppDir/usr/share/applications/notes.desktop";
    let inspect = |cmd: &str| {
        std::fs::write(&file,format!("[Desktop Entry]\nType=Application\nName=Notes\nName[es]=Notas\nExec={cmd}\n[Desktop Action Other]\nExec=ignore")).unwrap();
        run(request)
    };
    let (ok, output) = inspect("\"/usr/bin/My Notes\" --ignored %F");
    assert!(ok && !output.contains("ignored") && !output.contains("Exec"));
    let view = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
    assert!(view.text.contains("Notas"));
    let options = super::method_choices("inspect_binary", &output);
    let (ok, report) = run(&options[0].command);
    assert!(ok && report.contains("ELF"), "{report}");
    assert!(choice(&inspect("\"My Notes\" %U").1).is_some());
    std::fs::write(root.join("Notes.AppDir/My Notes"), elf).unwrap();
    for cmd in [
        "\"My Notes\"",
        "../other",
        "env OTHER=value notes",
        "bash -c other",
        "%f",
    ] {
        assert!(choice(&inspect(cmd).1).is_none());
    }
    assert!(!inspect("notes\nExec=duplicate").0);
}

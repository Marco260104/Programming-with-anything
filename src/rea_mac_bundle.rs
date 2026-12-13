use super::{MethodChoice, Workspace};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

pub(super) fn is_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("app"))
        && path.is_dir()
}

pub(super) fn root(path: &Path) -> Option<&Path> {
    if is_bundle(path) {
        return Some(path);
    }
    let parent = path.parent()?;
    if path.file_name()? != "Info.plist" || parent.file_name()? != "Contents" {
        return None;
    }
    parent.parent().filter(|p| is_bundle(p))
}

pub(super) fn inspect(ws: &Workspace, bundle: &Path) -> Result<String, String> {
    const LIMIT: u64 = 256 * 1024;
    let path = ws.display(bundle);
    let info = ws.resolve(&format!("{path}/Contents/Info.plist"))?;
    if !info.is_file() {
        return Err("Missing Contents/Info.plist".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(info)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Info.plist exceeds 256 KiB".into());
    }
    let mut fields = crate::rea::bundle_metadata(&bytes)?;
    let exe = fields["CFBundleExecutable"]
        .as_str()
        .ok_or("Missing bundle executable")?;
    let target = format!("{path}/Contents/MacOS/{exe}");
    let present = ws.resolve(&target).is_ok_and(|file| file.is_file());
    fields["present"] = json!(present);
    let name = bundle
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid bundle name")?;
    Ok(
        json!({"format":"macOS app","path":path,"metadata":{(name):fields},
        "executable_path":present.then_some(target),
        "scope":"Declared bundle metadata only. Signature and permissions are unverified."})
        .to_string(),
    )
}

pub(super) fn choice(content: &str) -> Option<MethodChoice> {
    let report: Value = serde_json::from_str(content).ok()?;
    if report["format"] != "macOS app" {
        return None;
    }
    let root = report["path"].as_str()?;
    let target = report["executable_path"].as_str()?;
    let leaf = target.strip_prefix(&format!("{root}/Contents/MacOS/"))?;
    if !root.starts_with("/workspace/")
        || leaf.is_empty()
        || leaf.contains('/')
        || target.len() > 1024
        || target.contains(['"', '\\'])
        || target.chars().any(char::is_control)
        || target.split('/').any(|s| matches!(s, "." | ".."))
    {
        return None;
    }
    Some(MethodChoice {
        kind: "bundle_executable",
        label: leaf.to_owned(),
        command: format!("@rea \"{target}\" "),
    })
}

#[test]
fn follows_macos_bundle_from_chat_and_handles_missing_files() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let dir = root.join("My Notes.app/Contents");
    std::fs::create_dir_all(dir.join("MacOS")).unwrap();
    let info = dir.join("Info.plist");
    let xml = r#"<plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>Notes Core</string>
        <key>CFBundleName</key><string>Notas</string>
        <key>CFBundleSupportedPlatforms</key><array><string>MacOSX</string></array>
        <key>CFBundleURLTypes</key><array><dict>
          <key>CFBundleURLSchemes</key><array><string>notes-mac</string></array>
        </dict></array>
        <key>LSMinimumSystemVersion</key><string>13.1</string></dict></plist>"#;
    std::fs::write(&info, xml).unwrap();
    let run = |s: &str| {
        let action = super::rea_initial_action(s).unwrap();
        crate::flow::run_step(root, &action)
    };
    let request = r#"@rea "/workspace/My Notes.app""#;
    let (ok, missing) = run(request);
    assert!(ok && choice(&missing).is_none());
    let mut binary = [0u8; 64];
    binary[..8].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1]);
    binary[12] = 2;
    std::fs::write(dir.join("MacOS/Notes Core"), binary).unwrap();
    let (_, report) = run(request);
    assert_eq!(
        run(r#"@rea "/workspace/My Notes.app/Contents/Info.plist""#).1,
        report
    );
    let view = crate::rea::method_view::preview("inspect_binary", &report).unwrap();
    assert!(view.title.contains("macOS · Notas") && view.text.contains("macOS ≥ 13.1"));
    assert!(view.text.contains("CFBundleSupportedPlatforms · MacOSX"));
    assert!(view.text.contains("CFBundleURLSchemes · notes-mac"));
    let options = super::method_choices("inspect_binary", &report);
    let (ok, result) = run(&options[0].command);
    assert!(ok && result.contains("Mach-O"), "{result}");
    std::fs::write(&info, xml.replace("Notes Core", "../other")).unwrap();
    assert!(!run(request).0);
    std::fs::write(info, vec![0; 256 * 1024 + 1]).unwrap();
    assert!(!run(request).0);
}

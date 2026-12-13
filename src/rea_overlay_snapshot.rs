use super::Workspace;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

fn parse(text: &str, target: &str) -> Result<Value, String> {
    if !valid_id(target) {
        return Err("Invalid Android target package".into());
    }
    let mut current = false;
    let mut found = false;
    let mut seen = HashSet::new();
    let mut enabled = Vec::new();
    let mut disabled = 0;
    let mut unknown = 0;
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if valid_id(line) && line != "---" {
            current = line == target;
            if current && found {
                return Err("Repeated overlay target".into());
            }
            found |= current;
            continue;
        }
        if !current {
            continue;
        }
        let (status, name) = line.split_at_checked(3).ok_or("Invalid overlay row")?;
        let id = name
            .strip_prefix(' ')
            .ok_or("Invalid overlay separator")?
            .trim();
        if !valid_id(id) || !seen.insert(id) || seen.len() > 512 {
            return Err("Duplicate, invalid or excessive overlay entries".into());
        }
        match status {
            "[x]" => enabled.push(id),
            "[ ]" => disabled += 1,
            "---" => unknown += 1,
            _ => return Err("Unrecognized overlay state".into()),
        }
    }
    if !found || seen.is_empty() {
        return Err("No overlay records for this APK package".into());
    }
    let count = enabled.len();
    enabled.reverse();
    enabled.truncate(64);
    Ok(
        json!({"target":target,"enabled_highest_first":enabled,"enabled_count":count,
        "disabled_count":disabled,"unknown_count":unknown,"truncated":count>64,
        "scope":"Recorded cmd overlay list order only. No resource overrides applied. Device state may have changed."}),
    )
}

pub(super) fn attach(ws: &Workspace, apk: &Path, output: String) -> Result<String, String> {
    const MAX: u64 = 256 * 1024;
    let mut report: Value = serde_json::from_str(&output).map_err(|e| e.to_string())?;
    let target = report["manifest"]["elements"]
        .as_array()
        .and_then(|elements| elements.iter().find(|e| e["element"] == "manifest"))
        .and_then(|root| root["attributes"]["package"].as_str())
        .ok_or("APK has no literal manifest package")?;
    let path = format!("{}.overlays", ws.display(apk));
    let file = ws.resolve(&path)?;
    if !file.is_file() {
        return Err(format!("Expected Android overlay list at {path}"));
    }
    let mut text = String::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(MAX + 1).read_to_string(&mut text))
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX {
        return Err("Overlay list exceeds 256 KiB".into());
    }
    let mut snapshot = parse(&text, target)?;
    snapshot["source"] = json!(path);
    report["overlay_snapshot"] = snapshot;
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

#[test]
fn rejects_missing_ambiguous_or_invalid_overlay_groups() {
    for text in [
        "other\n[x] one",
        "notes\n[x] a\nnotes\n[x] b",
        "notes\n[x] a\n[ ] a",
        "notes\n[?] a",
        "notes\n[x] ../file",
    ] {
        assert!(parse(text, "notes").is_err());
    }
    let mut text = String::from("notes\n");
    for i in 0..70 {
        text.push_str(&format!("[x] overlay{i}\n"));
    }
    let report = parse(&text, "notes").unwrap();
    assert_eq!(report["enabled_highest_first"][0], "overlay69");
    assert_eq!(
        report["enabled_highest_first"].as_array().unwrap().len(),
        64
    );
    assert_eq!(report["truncated"], true);
}

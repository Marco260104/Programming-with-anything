use super::Workspace;
use serde_json::{Value, json};
use std::path::Path;

const EXTENSIONS: [&str; 6] = ["js", "jsx", "ts", "tsx", "mjs", "cjs"];

fn candidate(workspace: &Workspace, source: &Path, specifier: &str) -> Option<String> {
    if !(specifier.starts_with("./") || specifier.starts_with("../"))
        || specifier.contains(['?', '#', '%', '"', '\\', ':'])
        || specifier.chars().any(char::is_control)
    {
        return None;
    }
    let parent = workspace.display(source.parent()?);
    let mut parts: Vec<_> = parent.split('/').skip(2).collect();
    for part in specifier.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ if part.eq_ignore_ascii_case(".git") => return None,
            _ => parts.push(part),
        }
    }
    let base = format!("/workspace/{}", parts.join("/"));
    let path = workspace.resolve(&base).ok()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if path.is_file() {
        return EXTENSIONS
            .iter()
            .any(|s| s.eq_ignore_ascii_case(ext))
            .then(|| workspace.display(&path));
    }
    let mut found = None;
    for suffix in EXTENSIONS {
        for possible in [format!("{base}.{suffix}"), format!("{base}/index.{suffix}")] {
            let Ok(file) = workspace.resolve(&possible) else {
                continue;
            };
            if file.is_file() {
                if found.is_some() {
                    return None;
                }
                found = Some(workspace.display(&file));
            }
        }
    }
    found
}

pub(super) fn annotate(
    workspace: &Workspace,
    source: &Path,
    output: String,
) -> Result<String, String> {
    if !output.contains("\"candidates\"") {
        return Ok(output);
    }
    let mut report: Value = serde_json::from_str(&output).map_err(|e| e.to_string())?;
    for item in report["candidates"].as_array_mut().into_iter().flatten() {
        if !matches!(
            item["kind"].as_str(),
            Some("package_entry" | "import" | "dynamic_import" | "require" | "reexport")
        ) || item["name_truncated"] == true
        {
            continue;
        }
        if let Some(target) = item["name"]
            .as_str()
            .and_then(|name| candidate(workspace, source, name))
        {
            item["local_candidate"] = json!(target);
        }
    }
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

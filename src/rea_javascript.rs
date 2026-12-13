//! Bounded JavaScript metadata inspection inspired by REA.
#[path = "rea_js_syntax.rs"]
mod syntax;
use serde_json::{Value, json};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_SOURCE_BYTES: u64 = 1024 * 1024;
const MAX_ITEMS: usize = 40;
const MAX_LINE_CHARS: usize = 300;

pub fn inspect(path: &Path, display: &str) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Cannot open {display}: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("The target must be a regular file.".into());
    }
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "File exceeds the {MAX_SOURCE_BYTES}-byte inspection limit."
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err("File grew beyond the inspection limit.".into());
    }
    let source = std::str::from_utf8(&bytes)
        .map_err(|_| "Expected a UTF-8 JavaScript or package.json file.")?;
    let mut result = json!({"path":display,"size_bytes":bytes.len(),"analysis":"static source text; file was not executed"});
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("package.json"))
    {
        let manifest: Value =
            serde_json::from_str(source).map_err(|e| format!("Invalid package.json: {e}"))?;
        if !manifest.is_object() {
            return Err("package.json must contain an object.".into());
        }
        result["kind"] = json!("package.json");
        for field in ["name", "version", "main", "type"] {
            if let Some(value) = manifest.get(field).and_then(Value::as_str) {
                result[field] = json!(value.chars().take(MAX_LINE_CHARS).collect::<String>());
            }
        }
        let mut dependencies = Vec::new();
        let mut count = 0usize;
        for section in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            if let Some(map) = manifest.get(section).and_then(Value::as_object) {
                for (name, version) in map {
                    count += 1;
                    if dependencies.len() < MAX_ITEMS {
                        dependencies.push(json!({"section": section,"name":name.chars().take(200).collect::<String>(),"version":version.as_str().unwrap_or("").chars().take(200).collect::<String>()}));
                    }
                }
            }
        }
        result["dependencies"] = json!(dependencies);
        result["dependency_count"] = json!(count);
        result["truncated"] = json!(count > MAX_ITEMS);
    } else {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !["js", "mjs", "cjs", "jsx", "ts", "tsx"]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(extension))
        {
            return Err("Choose a JavaScript/TypeScript file or package.json.".into());
        }
        let parsed = syntax::inspect(source, extension)?;
        if parsed["skipped"].is_string() {
            result["analysis"] = json!("textual fallback");
            result["skipped"] = parsed["skipped"].clone();
            let mut candidates = Vec::new();
            let mut total = 0usize;
            for (index, line) in source.lines().enumerate() {
                let text = line.trim_start();
                let kind = if text.starts_with("import ")
                    || text.starts_with("import{")
                    || text.starts_with("export ")
                {
                    Some("import_or_export")
                } else if (text.starts_with("//#") || text.starts_with("//@"))
                    && text.contains("sourceMappingURL=")
                {
                    Some("source_map_comment")
                } else {
                    None
                };
                if let Some(kind) = kind {
                    total += 1;
                    if candidates.len() < MAX_ITEMS {
                        candidates.push(json!({"line":index + 1,"kind":kind,"text":text.chars().take(MAX_LINE_CHARS).collect::<String>(),"line_truncated":text.chars().count() > MAX_LINE_CHARS}));
                    }
                }
            }
            result["kind"] = json!("JavaScript/TypeScript source");
            result["candidates"] = json!(candidates);
            result["candidate_count"] = json!(total);
            result["truncated"] = json!(total > MAX_ITEMS);
            result["limitations"] = json!(
                "Textual candidates only, not parsed syntax; multiline declarations, block comments, dynamic imports and embedded source maps may be missed or misidentified."
            );
        } else {
            result["analysis"] = json!("Oxc syntax tree; source was not executed");
            result["kind"] = json!("JavaScript/TypeScript source");
            result["candidates"] = parsed["items"].clone();
            result["candidate_count"] = parsed["count"].clone();
            result["truncated"] = parsed["truncated"].clone();
            result["syntax_error"] = parsed["error"].clone();
            result["skipped"] = parsed["skipped"].clone();
            result["limitations"] = json!("Bounded syntax index only. Runtime behavior and module resolution are not inferred.");
        }
    }
    serde_json::to_string_pretty(&result).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_bounded_source_candidates_without_execution() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("entry.js");
        std::fs::write(
            &path,
            "import x from './x.js';\nexport {x};\n//# sourceMappingURL=entry.js.map\n",
        )
        .unwrap();
        let result: Value =
            serde_json::from_str(&inspect(&path, "/workspace/entry.js").unwrap()).unwrap();
        assert_eq!(result["candidate_count"], 3);
        assert_eq!(result["candidates"][2]["kind"], "source_map_comment");
        assert_eq!(result["candidates"][0]["name"], "./x.js");
        let source = r#"/* function fake() {} */
const text = "class Fake {}";
export class Notes {
  save(title: string) { return title; }
}
const load = async () => import("./store");
function main() { return require("notes"); }"#;
        std::fs::write(dir.path().join("notes.ts"), source).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/notes.ts analiza").unwrap();
        let (ok, output) = crate::flow::run_step(dir.path(), &action);
        assert!(ok, "{output}");
        let report: Value = serde_json::from_str(&output).unwrap();
        let items = report["candidates"].as_array().unwrap();
        for name in ["Notes", "save", "load", "./store", "main", "notes"] {
            assert!(items.iter().any(|item| item["name"] == name), "{report}");
        }
        assert!(!output.contains("fake") && !output.contains("Fake"));
        assert_eq!(items.iter().find(|v| v["name"] == "save").unwrap()["line"], 4);
    }
    #[test]
    fn distinguishes_parse_errors_and_bounded_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.js");
        std::fs::write(&path, "function broken( {").unwrap();
        let invalid: Value = serde_json::from_str(&inspect(&path, "large.js").unwrap()).unwrap();
        assert!(invalid["syntax_error"].is_string() && invalid["candidates"].is_null());
        std::fs::write(&path, "export function render() {}\n".repeat(10000)).unwrap();
        let large: Value = serde_json::from_str(&inspect(&path, "large.js").unwrap()).unwrap();
        assert_eq!(large["analysis"], "textual fallback");
        assert_eq!(large["candidates"].as_array().unwrap().len(), MAX_ITEMS);
        assert_eq!(large["truncated"], true);
    }

    #[test]
    fn indexes_the_mobile_client_without_running_it() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mobile/web/app.js");
        let report: Value = serde_json::from_str(&inspect(&path, "app.js").unwrap()).unwrap();
        assert!(report["syntax_error"].is_null() && report["skipped"].is_null(), "{}", report["skipped"]);
        assert!(report["candidate_count"].as_u64().unwrap() > 0);
        assert!(report["candidates"][0]["start_byte"].is_number());
    }

    #[test]
    fn reads_manifest_and_rejects_oversized_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("package.json");
        std::fs::write(&path, r#"{"name":"sample","dependencies":{"a":"^1"}}"#).unwrap();
        let result: Value =
            serde_json::from_str(&inspect(&path, "/workspace/package.json").unwrap()).unwrap();
        assert_eq!(result["name"], "sample");
        assert_eq!(result["dependency_count"], 1);
        File::create(&path)
            .unwrap()
            .set_len(MAX_SOURCE_BYTES + 1)
            .unwrap();
        assert!(inspect(&path, "/workspace/package.json").is_err());
    }
}

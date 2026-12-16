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

fn package_entries(manifest: &Value) -> (Vec<Value>, bool) {
    let mut entries = Vec::new();
    let mut pending = Vec::new();
    for field in ["main", "module", "browser", "react-native", "bin", "exports"] {
        if let Some(value) = manifest.get(field) {
            if field == "browser" && !value.is_string() { continue; }
            pending.push((field.to_owned(), value));
        }
    }
    let mut cursor = 0;
    let mut truncated = false;
    while cursor < pending.len() {
        if entries.len() == MAX_ITEMS { truncated = true; break; }
        let (field, value) = pending[cursor].clone();
        cursor += 1;
        if let Some(name) = value.as_str() {
            if name.is_empty() || name.starts_with('/') || name.contains('*') { continue; }
            if name.len() > MAX_LINE_CHARS { truncated = true; continue; }
            if field.starts_with("exports") && !name.starts_with("./") { continue; }
            let path = if name.starts_with("./") || name.starts_with("../") {
                name.to_owned()
            } else { format!("./{name}") };
            entries.push(json!({"kind":"package_entry","field":field,"name":path}));
        } else if field.starts_with("exports") || field == "bin" {
            let mut add = |key: &str, child| {
                if pending.len() >= 128 { truncated = true; return false; }
                if key.len() > 80 || field.len() > 128 || key.chars().any(char::is_control) {
                    truncated = true;
                    return true;
                }
                pending.push((format!("{field} / {key}"), child));
                true
            };
            if let Some(map) = value.as_object() {
                for (key, child) in map {
                    if !add(key, child) { break; }
                }
            } else if let Some(list) = value.as_array() {
                for (i, child) in list.iter().enumerate() {
                    if !add(&i.to_string(), child) { break; }
                }
            }
        }
    }
    (entries, truncated)
}

const REF_PAGE: usize = 32;
const EXCERPT_BYTES: usize = 8192;

fn indexed_token<'a>(token: &'a str, prefix: &str) -> Option<(&'a str, usize)> {
    let (id, part) = token.strip_prefix(prefix)?.split_once('-')?;
    if !matches!(id.len(), 24 | 28) || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index = part.parse::<usize>().ok()?;
    (index <= MAX_SOURCE_BYTES as usize).then_some((id, index))
}

pub fn choices(content: &str) -> Vec<crate::actions::MethodChoice> {
    if content.len() > 128 * 1024 || (!content.contains("\"local_candidate\"") && !content.contains("\"js_symbol\"") && !content.contains("\"next_page\"")) { return Vec::new(); }
    let Ok(report) = serde_json::from_str::<Value>(content) else { return Vec::new() };
    let Some(path) = report["path"].as_str() else { return Vec::new() };
    if !path.starts_with("/workspace/") || path.len() > 1024 || path.contains(['"', '\n', '\r']) {
        return Vec::new();
    }
    let mut choices: Vec<_> = report["candidates"].as_array().into_iter().flatten().filter_map(|item| {
        if let Some(target) = item["local_candidate"].as_str() {
            if !target.starts_with("/workspace/") || target.len() > 1024 || target.contains(['"', '\n', '\r']) {
                return None;
            }
            return Some(crate::actions::MethodChoice {
                kind: "module",
                label: match item["field"].as_str() {
                    Some(field) => format!("{field} · {}", target.trim_start_matches("/workspace/")),
                    None => format!("{} · L{}", target.trim_start_matches("/workspace/"), item["line"].as_u64()?),
                },
                command: format!("@rea \"{target}\" "),
            });
        }
        let id = item["js_symbol"].as_str()?;
        if !matches!(id.len(), 24 | 28) || !id.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
        let name: String = item["name"].as_str()?.chars().filter(|c| !c.is_control()).take(64).collect();
        let line = item["line"].as_u64()?;
        Some(crate::actions::MethodChoice {
            kind: "source",
            label: format!("{name} · L{line}"),
            command: format!("@rea \"{path}\" /js {id} "),
        })
    }).take(MAX_ITEMS).collect();
    for kind in ["previous_excerpt", "next_excerpt"] {
        let Some(token) = report[kind].as_str() else { continue };
        let Some((id, index)) = indexed_token(token, "excerpt-") else { continue };
        if report["symbol"]["js_symbol"] != id { continue; }
        let Some(count) = report["excerpt_count"].as_u64() else { continue };
        if index as u64 >= count { continue; }
        choices.push(crate::actions::MethodChoice {
            kind,
            label: format!("{} / {count}", index + 1),
            command: format!("@rea \"{path}\" /js {token} "),
        });
    }
    let symbol = &report["symbol"];
    if let Some(id) = symbol["js_symbol"].as_str().filter(|s| {
        matches!(s.len(), 24 | 28) && s.bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        let start = symbol["reference_start"].as_u64().unwrap_or(0);
        let count = symbol["reference_count"].as_u64().unwrap_or(0);
        for kind in ["previous_refs", "next_refs"] {
            let Some(token) = report[kind].as_str() else { continue };
            let Some((base, offset)) = indexed_token(token, "refs-") else { continue };
            if base != id || offset % REF_PAGE != 0 || offset as u64 >= count { continue; }
            choices.push(crate::actions::MethodChoice {
                kind,
                label: format!("{}–{} / {count}", offset + 1, count.min((offset + REF_PAGE) as u64)),
                command: format!("@rea \"{path}\" /js {token} "),
            });
        }
        if report["reference"].is_object() {
            let back = if start == 0 { id.to_owned() } else { format!("refs-{id}-{start}") };
            choices.push(crate::actions::MethodChoice {
                kind: "declaration",
                label: format!("L{}", symbol["line"].as_u64().unwrap_or(1)),
                command: format!("@rea \"{path}\" /js {back} "),
            });
        }
        for item in symbol["references"].as_array().into_iter().flatten().take(REF_PAGE) {
            let Some(token) = item["js_reference"].as_str() else { continue };
            if indexed_token(token, "ref-").is_none_or(|(base, n)| base != id || !(start..start.saturating_add(REF_PAGE as u64)).contains(&(n as u64))) { continue; }
            let (Some(line), Some(column)) = (item["line"].as_u64(), item["column"].as_u64()) else { continue };
            choices.push(crate::actions::MethodChoice {
                kind: match item["kind"].as_str() {
                    Some("call") => "call",
                    Some("construct") => "construct",
                    _ => "reference",
                },
                label: format!("L{line} · C{column}"),
                command: format!("@rea \"{path}\" /js {token} "),
            });
        }
    }
    if let Some(token) = report["next_page"].as_str().and_then(|s| s.strip_prefix("page-")) {
        if token.len() == 28 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
            let start = report["page_start"].as_u64().unwrap_or_default();
            let count = report["candidate_count"].as_u64().unwrap_or_default();
            choices.push(crate::actions::MethodChoice {
                kind: "next",
                label: format!("{} / {count}", start.saturating_add(MAX_ITEMS as u64 + 1)),
                command: format!("@rea \"{path}\" /js page-{token} "),
            });
        }
    }
    choices
}

#[cfg(test)]
pub fn inspect(path: &Path, display: &str) -> Result<String, String> {
    inspect_symbol(path, display, None)
}

pub fn inspect_symbol(path: &Path, display: &str, selected: Option<&str>) -> Result<String, String> {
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
    use sha2::{Digest, Sha256};
    let fingerprint = format!("{:x}", Sha256::digest(&bytes));
    let reference = selected.and_then(|s| indexed_token(s, "ref-"));
    let refs_page = selected.and_then(|s| indexed_token(s, "refs-"));
    let ref_start = refs_page.map_or_else(|| reference.map_or(0, |(_, n)| n / REF_PAGE * REF_PAGE), |(_, n)| n);
    if ref_start % REF_PAGE != 0 || ref_start > source.len() {
        return Err("Invalid reference page.".into());
    }
    let selected = reference.or(refs_page).map(|(id, _)| id).or(selected);
    let (selected, part) = match selected.and_then(|s| indexed_token(s, "excerpt-")) {
        Some((id, index)) => (Some(id), index),
        None => (selected, 0),
    };
    let page = selected.and_then(|id| id.strip_prefix("page-"));
    let mut selected_slot = None;
    let skip = if let Some(token) = page.or(selected) {
        if !matches!(token.len(), 24 | 28) || !token.bytes().all(|b| b.is_ascii_hexdigit())
            || !token.starts_with(&fingerprint[..20]) {
            return Err("Invalid selection or file changed. Inspect the file again.".into());
        }
        let offset = usize::from_str_radix(&token[20..], 16).map_err(|e| e.to_string())?;
        if offset > bytes.len() || (page.is_some() && (offset == 0 || offset % MAX_ITEMS != 0)) {
            return Err("Invalid syntax index offset".into());
        }
        if page.is_none() { selected_slot = Some((offset % MAX_ITEMS, ref_start)); }
        offset / MAX_ITEMS * MAX_ITEMS
    } else { 0 };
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
        let mut counts = json!({});
        let mut count = 0usize;
        for section in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            if let Some(map) = manifest.get(section).and_then(Value::as_object) {
                counts[section] = json!(map.len());
                count += map.len();
                for (name, version) in map.iter().take(MAX_ITEMS - dependencies.len()) {
                    dependencies.push(json!({
                        "section": section,
                        "name": name.chars().take(200).collect::<String>(),
                        "version": version.as_str().unwrap_or("").chars().take(200).collect::<String>()
                    }));
                }
            }
        }
        result["dependencies"] = json!(dependencies);
        result["dependency_count"] = json!(count);
        result["dependency_counts"] = counts;
        let (entries, limited) = package_entries(&manifest);
        result["candidates"] = Value::Array(entries);
        result["entries_truncated"] = json!(limited);
        result["truncated"] = json!(limited || count > MAX_ITEMS);
    } else {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !["js", "mjs", "cjs", "jsx", "ts", "tsx"]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(extension))
        {
            return Err("Choose a JavaScript/TypeScript file or package.json.".into());
        }
        let parsed = syntax::inspect(source, extension, skip, selected_slot)?;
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
            result["page_start"] = json!(skip);
            if parsed["truncated"] == true {
                result["next_page"] = json!(format!("page-{}{:08x}", &fingerprint[..20], skip + MAX_ITEMS));
            }
            result["candidates"] = parsed["items"].clone();
            result["candidate_count"] = parsed["count"].clone();
            result["truncated"] = parsed["truncated"].clone();
            result["syntax_error"] = parsed["error"].clone();
            result["skipped"] = parsed["skipped"].clone();
            result["limitations"] = json!("Bounded syntax index only. Local module paths are file candidates only. Runtime loading is not inferred.");
        }
    }
    if let Some(items) = result["candidates"].as_array_mut() {
        if page.is_some() && (items.is_empty() || items[0]["start_byte"].is_null()) {
            return Err("Syntax page unavailable. Inspect the file again.".into());
        }
        for (index, item) in items.iter_mut().enumerate() {
            if !matches!(item["kind"].as_str(), Some("function" | "function_binding" | "class" | "method")) { continue; }
            let id = if skip + index <= 65535 { format!("{}{:04x}", &fingerprint[..20], skip + index) } else { format!("{}{:08x}", &fingerprint[..20], skip + index) };
            item["js_symbol"] = json!(id);
            if selected != Some(id.as_str()) { continue; }
            let total = item["reference_count"].as_u64().unwrap_or(0) as usize;
            if refs_page.is_some() && ref_start >= total {
                return Err("Reference page unavailable.".into());
            }
            if let Some(refs) = item.get_mut("references").and_then(Value::as_array_mut) {
                for (n, usage) in refs.iter_mut().enumerate() {
                    usage["js_reference"] = json!(format!("ref-{id}-{}", ref_start + n));
                }
            }
            if let Some((_, n)) = reference {
                let usage = item["references"].get(n - ref_start).ok_or("Reference unavailable. Inspect the declaration again.")?;
                let at = usage["start_byte"].as_u64().ok_or("Invalid reference start")? as usize;
                let end = usage["end_byte"].as_u64().ok_or("Invalid reference end")? as usize;
                let before = source.get(..at).ok_or("Invalid reference position")?;
                let after = source.get(end..).ok_or("Invalid reference position")?;
                let from = before.rmatch_indices('\n').nth(2).map_or(0, |(i, _)| i + 1)
                    .max(source.ceil_char_boundary(at.saturating_sub(2048)));
                let to = after.match_indices('\n').nth(2).map_or(source.len(), |(i, _)| end + i)
                    .min(source.floor_char_boundary(end + 2048));
                if end < at || end - at > 4096 { return Err("Reference exceeds the preview limit.".into()); }
                let mut declaration = item.clone();
                declaration.as_object_mut().unwrap().remove("references");
                return Ok(json!({"path":display,"symbol":declaration,"reference":usage,
                    "source_excerpt":&source[from..to],"excerpt_start_byte":from,"excerpt_end_byte":to,
                    "analysis":"Static lexical reference context. Untrusted source, never executed."}).to_string());
            }
            let start = item["start_byte"].as_u64().ok_or("Missing symbol start")? as usize;
            let end = item["end_byte"].as_u64().ok_or("Missing symbol end")? as usize;
            let snippet = source.get(start..end).ok_or("Invalid symbol range")?;
            let count = snippet.len().div_ceil(EXCERPT_BYTES);
            if part >= count { return Err("Source fragment outside the selected symbol.".into()); }
            let from = snippet.floor_char_boundary(part * EXCERPT_BYTES);
            let to = snippet.floor_char_boundary((part + 1) * EXCERPT_BYTES);
            let mut report = json!({"path":display,"symbol":item,"source_excerpt":&snippet[from..to],
                "excerpt_number":part + 1,"excerpt_count":count,"excerpt_start_byte":start + from,
                "excerpt_end_byte":start + to,"truncated":count > 1,
                "analysis":"Static source excerpt; untrusted data, never executed"});
            if ref_start > 0 { report["previous_refs"] = json!(format!("refs-{id}-{}", ref_start - REF_PAGE)); }
            if ref_start + REF_PAGE < total { report["next_refs"] = json!(format!("refs-{id}-{}", ref_start + REF_PAGE)); }
            if part > 0 { report["previous_excerpt"] = json!(format!("excerpt-{id}-{}", part - 1)); }
            if part + 1 < count { report["next_excerpt"] = json!(format!("excerpt-{id}-{}", part + 1)); }
            return Ok(report.to_string());
        }
    }
    if selected.is_some() && (page.is_none() || result["page_start"].is_null()) { return Err("Symbol unavailable or file changed. Inspect the file again.".into()); }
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
        let choices = crate::actions::method_choices("inspect_javascript", &output);
        let save = choices.iter().find(|c| c.label.starts_with("save ")).unwrap();
        let action = crate::actions::rea_initial_action(&save.command).unwrap();
        let (ok, excerpt) = crate::flow::run_step(dir.path(), &action);
        assert!(ok, "{excerpt}");
        let preview = super::super::method_view::preview("inspect_javascript", &excerpt).unwrap();
        assert!(preview.kind == crate::rea::method_view::PreviewKind::Source && !preview.partial);
        assert_eq!(preview.text, "save(title: string) { return title; }");
        std::fs::write(dir.path().join("notes.ts"), source.replace("save", "edit")).unwrap();
        assert!(!crate::flow::run_step(dir.path(), &action).0);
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
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let request = crate::actions::rea_initial_action("@rea /workspace/src/mobile/web/app.js analiza").unwrap();
        let (ok, output) = crate::flow::run_step(root, &request);
        assert!(ok);
        let choices = crate::actions::method_choices("inspect_javascript", &output);
        let selected = crate::actions::rea_initial_action(&choices[0].command).unwrap();
        let (ok, excerpt) = crate::flow::run_step(root, &selected);
        assert!(ok);
        let preview = super::super::method_view::preview("inspect_javascript", &excerpt).unwrap();
        assert!(preview.kind == crate::rea::method_view::PreviewKind::Source && !preview.text.is_empty());
        assert!(std::fs::read_to_string(&path).unwrap().contains(&preview.text));
        assert!(report["candidates"][0]["start_byte"].is_number());
    }

    #[test]
    fn browses_past_imports_and_rejects_stale_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("my notes.ts");
        let mut source = "import './helpers';\n".repeat(40);
        for i in 0..41 { source.push_str(&format!("function save{i}() {{ return {i}; }}\n")); }
        std::fs::write(&path, source).unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            crate::flow::run_step(dir.path(), &action)
        };
        let (ok, first) = run(r#"@rea "/workspace/my notes.ts""#);
        assert!(ok);
        let choices = choices(&first);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].kind, "next");
        let (ok, second) = run(&choices[0].command);
        assert!(ok, "{second}");
        let second = self::choices(&second);
        assert_eq!(second.len(), 41);
        let (ok, last) = run(&second[40].command);
        assert!(ok, "{last}");
        let last = self::choices(&last);
        assert_eq!(last.len(), 1);
        let (ok, output) = run(&last[0].command);
        assert!(ok && output.contains("function save40() { return 40; }"), "{output}");
        std::fs::write(&path, "function changed() {}").unwrap();
        assert!(!run(&choices[0].command).0);
        assert!(!run(&last[0].command).0);
    }

    #[test]
    fn navigates_reference_pages_and_keeps_the_current_page_on_return() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("notes.js");
        std::fs::write(&file, format!("function save() {{}}\n{}", "save();\n".repeat(71))).unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            crate::flow::run_step(project.path(), &action)
        };
        let mut command = choices(&run("@rea /workspace/notes.js").1)[0].command.clone();
        let mut lines = Vec::new();
        for page in 0..3 {
            let (ok, report) = run(&command);
            assert!(ok, "{report}");
            let links = choices(&report);
            let calls: Vec<_> = links.iter().filter(|l| l.kind == "call").collect();
            assert_eq!(calls.len(), if page == 2 { 7 } else { REF_PAGE });
            lines.extend(calls.iter().map(|l| l.label.clone()));
            let (ok, context) = run(&calls.last().unwrap().command);
            assert!(ok, "{context}");
            assert_eq!(run(&choices(&context)[0].command).1, report);
            assert_eq!(links.iter().any(|l| l.kind == "previous_refs"), page > 0);
            if page < 2 {
                command = links.iter().find(|l| l.kind == "next_refs").unwrap().command.clone();
            } else {
                assert!(!links.iter().any(|l| l.kind == "next_refs"));
            }
        }
        assert_eq!(lines, (2..=72).map(|n| format!("L{n} · C1")).collect::<Vec<_>>());
        assert!(!run(&command.replace("-64 ", "-65 ")).0);
        assert!(!run(&command.replace("-64 ", "-96 ")).0);
        std::fs::write(file, "function save() {}").unwrap();
        assert!(!run(&command).0);
    }

    #[test]
    fn opens_distinct_reference_contexts_and_returns_to_definition() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("my notes.js");
        std::fs::write(&file, "function save() {}\nfunction shadow(save) { save(); }\n\n\n\n'📓'; save(); save();\nconst handler = save;").unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            crate::flow::run_step(project.path(), &action)
        };
        let listing = run(r#"@rea "/workspace/my notes.js""#).1;
        let definition = run(&choices(&listing)[0].command).1;
        let links = choices(&definition);
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].kind, "call");
        assert_eq!(links[0].label, "L6 · C6");
        assert_eq!(links[1].label, "L6 · C14");
        assert_eq!(links[2].kind, "reference");
        let (ok, context) = run(&links[1].command);
        assert!(ok, "{context}");
        let view = crate::rea::method_view::preview("inspect_javascript", &context).unwrap();
        assert!(view.title.contains("L6 · C14"));
        assert!(view.text.contains("save(); save();") && !view.text.contains("shadow"));
        assert_eq!(run(&choices(&context)[0].command).1, definition);
        assert!(!run(&links[1].command.replace("-1 ", "-31 ")).0);
        std::fs::write(file, "function save() {}").unwrap();
        assert!(!run(&links[0].command).0);
    }

    #[test]
    fn follows_lexical_uses_without_mixing_shadowed_names() {
        let project = tempfile::tempdir().unwrap();
        let source = "function save() {}\nsave();\nfunction other(save) { save(); }\nconst fnRef = save;\nconst note = () => save();\nnote();\nclass Notes {}\nnew Notes();\nsave = note;\nsave += 1;";
        std::fs::write(project.path().join("notes.js"), source).unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            output
        };
        let list = choices(&run("@rea /workspace/notes.js"));
        for (name, expected) in [("save", vec![(2,"call"),(4,"reference"),(5,"call"),(9,"write"),(10,"read_write")]),
            ("note", vec![(6,"call"),(9,"reference")]), ("Notes", vec![(8,"construct")])] {
            let entry = list.iter().find(|item| item.label.starts_with(name)).unwrap();
            let output = run(&entry.command);
            let report: Value = serde_json::from_str(&output).unwrap();
            let preview = super::super::method_view::preview("inspect_javascript", &output).unwrap();
            if name == "save" { assert_eq!(preview.references.as_deref(), Some("5 · L2, L4, L5, L9, L10")); }
            let refs = report["symbol"]["references"].as_array().expect(&output);
            assert_eq!(refs.len(), expected.len(), "{output}");
            for (item, (line, kind)) in refs.iter().zip(expected) {
                assert_eq!(item["line"], line);
                assert_eq!(item["kind"], kind);
            }
        }
    }

    #[test]
    fn follows_local_modules_without_leaving_the_project_or_guessing_ambiguous_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src/store")).unwrap();
        for file in ["src/store/index.ts", "shared notes.js", "src/view.tsx", "src/a.js", "src/a.ts"] {
            std::fs::write(root.join(file), "export function save() {}").unwrap();
        }
        std::fs::write(root.join("src/app.ts"), r#"
            import "./store";
            export {save} from "../shared notes.js";
            const view = import("./view");
            require("./a");
            import "../../outside.js";
            import "some-package";
        "#).unwrap();
        let run = |command: &str| {
            let action = crate::actions::rea_initial_action(command).unwrap();
            let (ok, output) = crate::flow::run_step(root, &action);
            assert!(ok, "{output}");
            choices(&output)
        };
        let links = run("@rea /workspace/src/app.ts");
        assert_eq!(links.len(), 3);
        assert!(links[0].command.contains("store/index.ts"));
        assert!(links[1].command.contains("shared notes.js"));
        assert!(links[2].command.contains("view.tsx"));
        for link in links {
            assert_eq!(link.kind, "module");
            assert!(run(&link.command)[0].label.starts_with("save"));
        }
    }

    #[test]
    fn pages_unicode_source_without_gaps_and_rejects_stale_excerpts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.js");
        let mut code = String::from("function notes() { let text = '';\n");
        code.push_str(&"text += 'note';\n".repeat(480));
        code.push_str("text += '");
        code.push_str(&"a".repeat(EXCERPT_BYTES - code.len() - 1));
        code.push_str("📓");
        code.push_str("';\n");
        code.push_str(&"text += 'note';\n".repeat(520));
        code.push_str("return text + 'end");
        code.push_str("'; }");
        std::fs::write(&file, &code).unwrap();
        let run = |command: &str| {
            let action = crate::actions::rea_initial_action(command).unwrap();
            crate::flow::run_step(dir.path(), &action)
        };
        let mut command = choices(&run("@rea /workspace/notes.js").1)[0].command.clone();
        let mut joined = String::new();
        let mut previous = None;
        for number in 1..=3 {
            let (ok, output) = run(&command);
            assert!(ok, "{output}");
            let view = crate::rea::method_view::preview("inspect_javascript", &output).unwrap();
            assert!(view.title.contains(&format!("{number}/3")));
            joined.push_str(&view.text);
            let options = choices(&output);
            if let Some(expected) = previous {
                assert_eq!(run(&options[0].command).1, expected);
            }
            previous = Some(output);
            if number < 3 {
                command = options.last().unwrap().command.clone();
            } else {
                assert_eq!(options.len(), 1);
            }
        }
        assert_eq!(joined, code);
        assert!(!run(&command.replace("-2 ", "-3 ")).0);
        std::fs::write(file, "function notes() {}").unwrap();
        assert!(!run(&command).0);
    }

    #[test]
    fn opens_manifest_entries_from_chat_without_running_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("app")).unwrap();
        for name in ["index.js", "lib.mjs", "my tool.cjs", "view.ts"] {
            std::fs::write(root.join("app").join(name), "export function notes() {}").unwrap();
        }
        std::fs::write(root.join("app/package.json"), r#"{
            "main":"index.js", "module":"./lib.mjs", "bin":{"notes":"my tool.cjs"},
            "exports":{".":{"import":["./missing.js","./view.ts"]},"./other":"../../outside.js"},
            "scripts":{"start":"index.js"}
        }"#).unwrap();
        let run = |command: &str| {
            let action = crate::actions::rea_initial_action(command).unwrap();
            let (ok, output) = crate::flow::run_step(root, &action);
            assert!(ok, "{output}");
            choices(&output)
        };
        let links = run("@rea /workspace/app/package.json");
        assert_eq!(links.len(), 4);
        assert!(links.iter().any(|link| link.label.contains("exports / . / import / 1")));
        for link in links {
            assert!(run(&link.command)[0].label.starts_with("notes"));
        }
        let (items, limited) = package_entries(&json!({"exports":vec!["./index.js"; 200]}));
        assert!(limited);
        assert_eq!(items.len(), MAX_ITEMS);
    }

    #[test]
    fn package_preview_counts_all_dependencies_and_links_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let mut manifest = json!({"name":"notes","version":"1.2","main":"notes.js","devDependencies":{"check":"1"}});
        for i in 0..73 { manifest["dependencies"][format!("lib{i}")] = json!("1"); }
        std::fs::write(root.join("package.json"), manifest.to_string()).unwrap();
        std::fs::write(root.join("notes.js"), "export function save() {}").unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/package.json").unwrap();
        let (ok, output) = crate::flow::run_step(root, &action);
        assert!(ok);
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["dependencies"].as_array().unwrap().len(), MAX_ITEMS);
        assert_eq!(report["dependency_count"], 74);
        let card = crate::rea::method_view::preview("inspect_javascript", &output).unwrap();
        assert_eq!(card.title, "notes 1.2");
        assert!(card.partial && card.text.contains("dependencies · 73"));
        assert!(card.text.contains("devDependencies · 1") && card.text.contains("main → notes.js"));
        assert_eq!(choices(&output).len(), 1);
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

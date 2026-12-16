use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum PreviewKind {
    #[serde(rename = "reaDependencies")]
    Dependencies,
    #[serde(rename = "reaFirmware")]
    Firmware,
    #[serde(rename = "reaBootLayout")]
    BootLayout,
    #[serde(rename = "reaLinux")]
    Linux,
    #[serde(rename = "reaWindows")]
    Windows,
    #[serde(rename = "reaRuntimeModules")]
    RuntimeModules,
    #[serde(rename = "reaDexSearch")]
    DexSearch,
    #[serde(rename = "reaAndroid")]
    Android,
    #[serde(rename = "reaAndroidResource")]
    AndroidResource,
    #[serde(rename = "reaMachO")]
    MachO,
    #[serde(rename = "reaBundle")]
    Bundle,
    #[serde(rename = "reaSource")]
    Source,
    #[serde(rename = "reaAssembly")]
    Assembly,
    #[serde(rename = "reaPseudo")]
    Pseudo,
    #[serde(rename = "reaInstructions")]
    Instructions,
    #[serde(rename = "reaIdmap")]
    Idmap,
    #[serde(rename = "reaPackage")]
    Package,
}

#[derive(Clone, Serialize)]
pub struct Preview {
    pub title: String,
    pub text: String,
    pub kind: PreviewKind,
    pub references: Option<String>,
    pub register_code: Option<String>,
    pub targets: Vec<crate::actions::MethodChoice>,
    pub partial: bool,
}

fn android_field(element: &Value, key: &str, configured: bool) -> Option<String> {
    let raw = &element["attributes"][key];
    let value = if raw.as_str().is_some_and(|s| s.starts_with("@0x")) {
        let reference = element["resource_references"].as_array()?.iter()
            .find(|r| r["attribute"] == key && r["id"].as_str() == raw.as_str().unwrap_or_default().strip_prefix('@'))?;
        &reference[if configured { "selected_value" } else { "resolved_default" }]
    } else { raw };
    match value {
        Value::String(s) if !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn dex_search_preview(report: &Value) -> Option<Preview> {
    let query: String = report["dex_method_query"].as_str()?.chars()
        .filter(|c| !c.is_control()).take(128).collect();
    let pages = report["pages"].as_array().map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(report));
    let mut partial = report["search_complete"] == false;
    let mut lines = Vec::new();
    let mut scanned = 0u64;
    let mut matches = 0usize;
    for page in pages.iter().take(16) {
        let name: String = page["dex"].as_str()?.rsplit('/').next()?.chars()
            .filter(|c| !c.is_control()).take(64).collect();
        let search = &page["search"];
        if let Some(error) = page["error"].as_str().or_else(|| search["skipped"].as_str()) {
            partial = true;
            let reason: String = error.chars().filter(|c| !c.is_control()).take(96).collect();
            lines.push(format!("× {name} · {reason}"));
            continue;
        }
        let count = search["matches"].as_array()?.len();
        let checked = search["scanned"].as_u64()?;
        matches += count;
        scanned = scanned.saturating_add(checked);
        let more = search["next_dex_start"].is_number();
        partial |= more || search["dex_start"].as_u64().unwrap_or(0) != 0;
        let tail = if more { " …" } else { "" };
        lines.push(format!("{name} · {count} / {checked}{tail}"));
    }
    partial |= pages.len() > 16;
    if let Some(pending) = report["pending_entries"].as_array().filter(|list| !list.is_empty()) {
        partial = true;
        for name in pending.iter().take(4).filter_map(Value::as_str) {
            let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
            lines.push(format!("… {name}"));
        }
        let count = report["pending_count"].as_u64().unwrap_or(pending.len() as u64);
        if count > 4 { lines.push(format!("… +{}", count - 4)); }
    }
    if lines.is_empty() { lines.push("DEX · 0".into()); }
    Some(Preview {
        title: format!("{query} · {matches} / {scanned}"),
        text: lines.join("\n"), kind: PreviewKind::DexSearch, partial,
        references: None, register_code: None, targets: Vec::new(),
    })
}

fn apk_preview(report: &Value) -> Option<Preview> {
    let manifest = &report["manifest"];
    let elements = manifest["elements"].as_array()?;
    let configured = manifest["resource_resolution"]["requested_configuration_hex"].is_string();
    let find = |tag: &str| elements.iter().find(|e| e["element"] == tag);
    let root = find("manifest")?;
    let package = android_field(root, "package", configured);
    let app = find("application");
    let label = app.and_then(|e| android_field(e, "label", configured));
    let mut partial = manifest["truncated"] == true || package.is_none()
        || (label.is_none() && app.is_some_and(|e| !e["attributes"]["label"].is_null()));
    let title = format!("APK · {}", label.as_ref().or(package.as_ref())?);
    let mut lines = Vec::new();
    if let Some(id) = package { lines.push(id); }
    for (tag, keys) in [("manifest", ["versionName", "versionCode"]), ("uses-sdk", ["minSdkVersion", "targetSdkVersion"])] {
        if let Some(element) = find(tag) {
            for key in keys {
                if let Some(value) = android_field(element, key, configured) {
                    lines.push(format!("{key} · {value}"));
                } else if !element["attributes"][key].is_null() { partial = true; }
            }
        }
    }
    if let Some(count) = report["dex_entry_count"].as_u64() { lines.push(format!("DEX · {count}")); }
    for (key, total, label) in [("dex", "dex_entry_count", "DEX"), ("native_libraries", "native_library_count", "ELF")] {
        let Some(entries) = report[key].as_array() else { continue };
        let omitted = report[total].as_u64().unwrap_or(0).saturating_sub(entries.len() as u64);
        if omitted > 0 {
            partial = true;
            lines.push(format!("… {label} +{omitted}"));
        }
        for entry in entries.iter().take(4) {
            let code = &entry["analysis"]["code"];
            let errors: Vec<_> = code["methods"].as_array().into_iter().flatten()
                .filter(|method| method["code"]["error"].is_string()).collect();
            let name: String = entry["name"].as_str().unwrap_or(label).chars()
                .filter(|c| !c.is_control()).take(64).collect();
            for method in errors.iter().take(4) {
                let index = method["method_index"].as_u64().unwrap_or(0);
                let reason: String = method["code"]["error"].as_str().unwrap_or("?").chars()
                    .filter(|c| !c.is_control()).take(96).collect();
                lines.push(format!("× {name} · #{index} · {reason}"));
            }
            partial |= !errors.is_empty() || code["reference_scan_complete"] == false;
            if errors.len() > 4 { lines.push(format!("… {name} · +{}", errors.len()-4)); }
            let error = entry["error"].as_str().or_else(|| code["skipped"].as_str());
            if error.is_none() && code["truncated"] != true { continue; }
            partial = true;
            let name: String = entry["name"].as_str().unwrap_or(label).chars()
                .filter(|c| !c.is_control()).take(64).collect();
            if let Some(error) = error {
                let reason: String = error.chars().filter(|c| !c.is_control()).take(96).collect();
                lines.push(format!("× {name} · {reason}"));
            } else {
                lines.push(format!("… {name}"));
            }
        }
    }
    let launchers = &manifest["launchers"];
    if let Some(entries) = launchers["entries"].as_array() {
        partial |= entries.len() > 4 || launchers["truncated"] == true || launchers["status"] != "parsed";
        for entry in entries.iter().take(4) {
            let component = entry["component"].as_str()?;
            let activity = entry["activity"].as_str()?;
            let kind = match (entry["launcher"] == true, entry["leanback"] == true) {
                (true, true) => "MAIN + TV",
                (false, true) => "MAIN TV",
                _ => "MAIN",
            };
            let alias = if component == activity { String::new() } else { format!("{component} → ") };
            lines.push(format!("{kind} · {alias}{activity}"));
        }
    }
    let snapshot = &report["overlay_snapshot"];
    if let Some(enabled) = snapshot["enabled_highest_first"].as_array() {
        lines.push(format!("RRO · {} · ↓", snapshot["enabled_count"].as_u64()?));
        for (i, id) in enabled.iter().take(12).enumerate() {
            lines.push(format!("{}. {}", i + 1, id.as_str()?));
        }
        let mappings = &snapshot["manifest_mappings"];
        if let Some(rows) = mappings["matches"].as_array() {
            lines.push(format!("idmap · {}", rows.len()));
            for map in mappings["maps"].as_array().into_iter().flatten() {
                let status = map["status"].as_str()?;
                if status.starts_with("overlay_") {
                    lines.push(format!("APK · {} · {status}", map["overlay"].as_str()?));
                } else if map["overlay_apk"] == "matched" {
                    lines.push(format!("APK · CRC ✓ · {}", map["overlay"].as_str()?));
                }
                if status.starts_with("target_") {
                    let marker = if status == "target_crc_unavailable" { "?" } else { "≠" };
                    lines.push(format!("CRC {marker} · {}", map["overlay"].as_str()?));
                }
            }
            for row in rows.iter().take(8) {
                let target = row["mapping"]["overlay_id"].as_str().unwrap_or("inline");
                let mut line = format!("#{} · {} → {target}", row["priority_rank"].as_u64()?, row["resource"].as_str()?);
                let value = row.get("candidate_value").or_else(|| row["mapping"].get("text"));
                if let Some(value) = value {
                    let text = value.to_string();
                    line.push_str(" · ");
                    line.extend(text.chars().take(96));
                    if text.chars().count() > 96 { line.push('…'); }
                }
                lines.push(line);
            }
            partial |= rows.len() > 8 || mappings["partial"] == true;
        }
        partial |= enabled.len() > 12 || snapshot["unknown_count"].as_u64().unwrap_or(0) > 0;
    }
    let mut permissions = std::collections::BTreeSet::new();
    for element in elements.iter().filter(|e| matches!(e["element"].as_str(), Some("uses-permission" | "uses-permission-sdk-23" | "uses-permission-sdk-m"))) {
        if let Some(name) = android_field(element, "name", configured) {
            if permissions.len() < 32 { permissions.insert(name); }
            else if !permissions.contains(&name) { partial = true; }
        } else { partial = true; }
    }
    lines.extend(permissions.into_iter().map(|name| format!("• {name}")));
    Some(Preview {
        title, text: lines.join("\n"), kind: PreviewKind::Android, partial,
        references: None,
        register_code: None, targets: Vec::new(),
    })
}

#[path = "rea_apple_preview.rs"]
mod apple;

fn package_preview(content: &str) -> Option<Preview> {
    let report: Value = serde_json::from_str(content).ok()?;
    if report["kind"] != "package.json" { return None; }
    let name = report["name"].as_str().unwrap_or("package.json");
    let version = report["version"].as_str().unwrap_or("");
    let title = format!("{name} {version}").trim().chars().filter(|c| !c.is_control()).take(128).collect();
    let mut lines = vec![format!("package.json · {}", report["path"].as_str()?)];
    if let Some(dependencies) = report["dependencies"].as_array() {
        for section in ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"] {
            let n = report["dependency_counts"][section].as_u64().unwrap_or_else(||
                dependencies.iter().filter(|d| d["section"] == section).count() as u64);
            if n > 0 { lines.push(format!("{section} · {n}")); }
        }
    }
    let mut partial = report["truncated"] == true;
    for item in report["candidates"].as_array().into_iter().flatten() {
        let Some(target) = item["local_candidate"].as_str() else { continue };
        if lines.len() >= 15 { partial = true; break; }
        let field = item["field"].as_str()?;
        lines.push(format!("{field} → {}", target.trim_start_matches("/workspace/")));
    }
    Some(Preview {
        kind: PreviewKind::Package, title, text: lines.join("\n"), partial,
        references: None, register_code: None, targets: Vec::new(),
    })
}

pub fn preview(name: &str, content: &str) -> Option<Preview> {
    if name == "inspect_binary" && content.len() <= 256 * 1024 && content.contains("\"Android runtime resource lookup\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["analysis"] == "Android runtime resource lookup" {
            let package = report["package"].as_str()?;
            let resource = report["resource"].as_str()?;
            let output = report["command_output"].as_str()?;
            let limit = output.floor_char_boundary(2048);
            return Some(Preview { title: format!("{package}:{resource}"), text: output[..limit].to_owned(),
                kind: PreviewKind::AndroidResource, partial: limit < output.len(), references: None,
                register_code: None, targets: Vec::new() });
        }
    }
    if name == "inspect_binary" && content.len() <= 128 * 1024
        && content.contains("\"Windows runtime module snapshot\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["analysis"] == "Windows runtime module snapshot" {
            let file = report["path"].as_str()?.rsplit('/').next()?;
            let pid = report["pid"].as_u64()?;
            let modules = report["modules"].as_array()?;
            let text = modules.iter().take(20).map(|module| {
                let name: String = module["name"].as_str()?.chars().filter(|c| !c.is_control()).take(120).collect();
                Some(format!("{name} · {} B", module["image_size_bytes"].as_u64()?))
            }).collect::<Option<Vec<_>>>()?.join("\n");
            return Some(Preview { title: format!("{file} · PID {pid}"), text, kind: PreviewKind::RuntimeModules,
                partial: modules.len() > 20 || report["truncated"] == true,
                references: None, register_code: None, targets: Vec::new() });
        }
    }
    if name == "inspect_binary" && content.len() <= 8192 && content.contains("\"boot_layout\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        let layout = &report["boot_layout"];
        let mut lines = vec![format!("v{} · {} B/page", layout["header_version"].as_u64()?, layout["page_size_bytes"].as_u64()?)];
        for section in layout["sections"].as_array()? {
            lines.push(format!("{} · {:#x} · {} B", section["name"].as_str()?, section["offset"].as_u64()?, section["size_bytes"].as_u64()?));
        }
        return Some(Preview { title: report["format"].as_str()?.to_owned(), text: lines.join("\n"),
            kind: PreviewKind::BootLayout, partial: false, references: None, register_code: None, targets: Vec::new() });
    }
    if name == "inspect_javascript" && content.len() <= 128 * 1024 && content.contains("\"package.json\"") {
        if let Some(card) = package_preview(content) { return Some(card); }
    }
    if name == "inspect_javascript" && content.len() <= 65536 && content.contains("\"source_excerpt\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        let item = &report["symbol"];
        let name: String = item["name"].as_str()?.chars().filter(|c| !c.is_control()).take(80).collect();
        let file = report["path"].as_str()?.rsplit('/').next()?;
        let mut title = format!("{file} · {name} · L{}", item["line"].as_u64()?);
        if let Some(line) = report["reference"]["line"].as_u64() {
            title = format!("{file} · {name} · L{line} · C{}", report["reference"]["column"].as_u64()?);
        }
        if let Some(count) = report["excerpt_count"].as_u64().filter(|n| *n > 1) {
            title.push_str(&format!(" · {}/{count}", report["excerpt_number"].as_u64()?));
        }
        let references = item["references"].as_array().map(|items| {
            let mut lines = items.iter().filter_map(|r| r["line"].as_u64()).collect::<Vec<_>>();
            lines.sort_unstable();
            lines.dedup();
            let labels = lines.iter().map(|line| format!("L{line}")).collect::<Vec<_>>().join(", ");
            let count = item["reference_count"].as_u64().unwrap_or(items.len() as u64);
            let start = item["reference_start"].as_u64().unwrap_or(0);
            let tail = if start + (items.len() as u64) < count { " …" } else { "" };
            let count = if item["references_truncated"] == true {
                format!("{}–{} / {count}", start + 1, start + items.len() as u64)
            } else { count.to_string() };
            if labels.is_empty() { count.to_string() } else { format!("{count} · {labels}{tail}") }
        });
        return Some(Preview { title, references, text:report["source_excerpt"].as_str()?.to_owned(),
            kind: PreviewKind::Source, register_code:None, targets:Vec::new(),
            partial:report["truncated"] == true });
    }
    if name == "inspect_binary" && content.len() <= 65536 && content.contains("\"Linux desktop entry\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["format"] == "Linux desktop entry" {
            let entry = &report["desktop_entry"];
            let mut lines = Vec::new();
            for key in ["Name[es]", "GenericName", "Categories", "Terminal", "DBusActivatable"] {
                if let Some(value) = entry[key].as_str() { lines.push(format!("{key} · {value}")); }
            }
            if let Some(program) = report["program"].as_str() { lines.push(format!("Exec · {program}")); }
            if let Some(path) = report["local_candidate"].as_str() { lines.push(path.to_owned()); }
            if lines.is_empty() { lines.push(report["path"].as_str()?.to_owned()); }
            return Some(Preview {
                title: format!("Linux · {}", entry["Name"].as_str()?), text: lines.join("\n"),
                kind: PreviewKind::Linux, partial: report["local_candidate"].is_null(), references: None, register_code: None, targets: Vec::new(),
            });
        }
    }
    if name != "inspect_binary" {
        return None;
    }
    if content.len() <= 1024 * 1024 && content.contains("\"Native dependencies\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["format"] == "Native dependencies" {
            let mut lines = Vec::new();
            let mut partial = report["partial"] == true;
            for key in ["ProductName", "ProductVersion", "CompanyName"] {
                if let Some(text) = report["version_info"][key].as_str() { lines.push(text.to_owned()); }
            }
            for group in report["groups"].as_array()? {
                let libs = group["libraries"].as_array()?;
                lines.push(format!("{} · {}", group["machine"].as_str().unwrap_or("?"), libs.len()));
                if let Some(error) = group["error"].as_str() { lines.push(format!("× {error}")); }
                for lib in libs {
                    if lines.len() >= 72 { partial = true; break; }
                    lines.push(format!("• {}", lib.as_str()?));
                }
            }
            return Some(Preview { title: format!("{} · {}", report["binary_format"].as_str()?, report["path"].as_str()?.rsplit('/').next()?),
                text: lines.join("\n"), partial, kind: PreviewKind::Dependencies, references: None, register_code: None, targets: Vec::new() });
        }
    }
    if content.len() <= 512 * 1024 && content.contains("\"dex_method_query\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["dex_method_query"].is_string() { return dex_search_preview(&report); }
    }
    if content.len() <= 256 * 1024 && content.contains("\"Android idmap\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["format"] == "Android idmap" {
            let body = &report["body"];
            let path = |key: &str| report[key].as_str().unwrap_or("").chars()
                .filter(|c| !c.is_control()).take(256).collect::<String>();
            let mut lines = vec![format!("Target · {}", path("target_path")), format!("Overlay · {}", path("overlay_path"))];
            for (key, label) in [("target_entry_count","Target → Overlay"),("reverse_entry_count","Overlay → Target"),
                ("inline_value_count","Inline"),("configuration_count","Config")] {
                if let Some(n) = body[key].as_u64() { lines.push(format!("{label} · {n}")); }
            }
            return Some(Preview {
                kind: PreviewKind::Idmap, title: format!("Android idmap v{}", report["version"].as_u64()?),
                text: lines.join("\n"), partial: body["status"] != "parsed" || body["truncated"] == true,
                references: None, register_code: None, targets: Vec::new(),
            });
        }
    }
    if content.len() <= 8192 && content.contains("\"U-Boot legacy uImage\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["format"] == "U-Boot legacy uImage" {
            let name: String = report["name"].as_str()?.chars().filter(|c| !c.is_control()).collect();
            let mut lines = vec![format!("uImage · {} B", report["payload_size_bytes"].as_u64()?)];
            let trailing = report["trailing_bytes"].as_u64().unwrap_or(0);
            let mut partial = trailing > 0;
            if trailing > 0 { lines.push(format!("… +{trailing} B")); }
            for (key, label) in [("header_crc32", "Header"), ("payload_crc32", "Payload")] {
                let crc = &report[key];
                let expected = crc["expected"].as_str()?;
                let check = match crc["status"].as_str()? {
                    "match" => format!("✓ {expected}"),
                    "mismatch" => format!("✗ {expected} ≠ {}", crc["computed"].as_str()?),
                    "skipped_size_limit" => { partial = true; format!("— >128 MiB ({expected})") }
                    _ => return None,
                };
                lines.push(format!("{label} CRC32 · {check}"));
            }
            return Some(Preview {
                title: if name.is_empty() { "U-Boot".into() } else { format!("U-Boot · {name}") },
                text: lines.join("\n"), kind: PreviewKind::Firmware, partial, references: None, register_code: None, targets: Vec::new(),
            });
        }
    }
    if content.len() <= 2 * 1024 * 1024 && content.contains("\"APK (ZIP directory)\"") {
        let report: Value = serde_json::from_str(content).ok()?;
        if report["format"] == "APK (ZIP directory)" { return apk_preview(&report); }
    }
    if content.len() <= 4 * 1024 * 1024 && (content.contains("\"IPA\"") || content.contains("\"macOS app\"")) {
        if let Some(view) = apple::bundle(content) { return Some(view); }
    }
    if content.len() <= 4 * 1024 * 1024 && (content.contains("\"Universal Mach-O\"") || content.contains("\"Mach-O\"")) {
        if let Some(view) = native_preview(content).or_else(|| apple::standalone(content)) { return Some(view); }
    }
    if content.len() <= 512 * 1024 && content.contains("\"version_info\"") {
        #[derive(serde::Deserialize)]
        struct Pe { version_info: Value }
        #[derive(serde::Deserialize)]
        struct Report { pe_details: Pe }
        if let Ok(report) = serde_json::from_str::<Report>(content) {
            let info = report.pe_details.version_info;
            let product = info["ProductName"].as_str().or_else(|| info["FileDescription"].as_str()).unwrap_or("PE");
            let version = info["ProductVersion"].as_str().or_else(|| info["product_version"].as_str()).unwrap_or("");
            let identity = format!("{product} · {version}");
            if let Some(mut view) = native_preview(content) {
                view.title = format!("{identity} · {}", view.title);
                return Some(view);
            }
            let lines = ["file_version", "product_version", "CompanyName", "OriginalFilename"]
                .iter().filter_map(|key| info[*key].as_str().map(|value| format!("{key} · {value}")))
                .collect::<Vec<_>>();
            return Some(Preview {
                title: identity, text: lines.join("\n"), kind: PreviewKind::Windows, partial: false, references: None, register_code: None, targets: Vec::new(),
            });
        }
    }
    if content.contains("\"entry_disassembly\"") || content.contains("\"code_disassembly\"") {
        return native_preview(content);
    }
    if content.len() > 512 * 1024 || !content.contains("\"dex_method_index\"") {
        return None;
    }
    let report: Value = serde_json::from_str(content).ok()?;
    let index = report["dex_method_index"].as_u64()?;
    let [method] = report["code"]["methods"].as_array()?.as_slice() else {
        return None;
    };
    if method["method_index"].as_u64()? != index {
        return None;
    }
    let dex = report["dex"].as_str()?.rsplit('/').next()?;
    let title = format!("{} · {} · #{index}", method["name"].as_str()?, dex)
        .chars()
        .filter(|c| !c.is_control())
        .take(144)
        .collect();
    let body = &method["code"];
    let pseudo = body["complete"] == true && body["pseudocode"].is_array();
    let mut partial = body["decoded_all"] != true
        || body["instructions"].as_array().is_some_and(|instructions| {
            instructions.iter().any(|row| row["switch"]["cases_truncated"] == true)
        });
    let rows = if pseudo {
        body["structured_pseudocode"].as_array().or_else(|| body["pseudocode"].as_array())?
    } else {
        body["instructions"].as_array()?
    };
    let mut text = String::new();
    for row in rows {
        let line = if pseudo {
            row.as_str()?.to_owned()
        } else {
            let offset = row["offset_code_units"].as_u64()?;
            let instruction = row["instruction"]
                .as_str()
                .or_else(|| row["status"].as_str())?;
            let mut line = format!("{offset:04x}  {instruction}");
            if let (Some(default), Some(cases)) = (
                row["switch"]["default_code_units"].as_u64(),
                row["switch"]["cases"].as_array(),
            ) {
                use std::fmt::Write as _;
                let _ = write!(line, "\n      default → {default:04x}");
                for case in cases.iter().take(16) {
                    if let (Some(key), Some(target)) =
                        (case["key"].as_i64(), case["target_code_units"].as_u64())
                    {
                        let _ = write!(line, "\n      {key} → {target:04x}");
                    }
                }
                let total = row["switch"]["case_count"].as_u64().unwrap_or(cases.len() as u64);
                let omitted = total.saturating_sub(cases.len().min(16) as u64);
                if omitted > 0 {
                    partial = true;
                    let _ = write!(line, "\n      … (+{omitted})");
                }
            }
            line
        };
        if text.len() + line.len() + 1 > 8192 {
            partial = true;
            text.push('…');
            break;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
    }
    if !pseudo {
        if let (Some(done),Some(total),Some(reason)) = (body["decoded_code_units"].as_u64(),
            body["instruction_code_units"].as_u64(),body["stop_reason"].as_str()) {
            text.push_str(&format!("\nDEX · {done} / {total} · {reason}"));
        }
    }
    if text.is_empty() {
        return None;
    }
    let mut calls = Vec::new();
    for row in report["code"]["references"].as_array().into_iter().flatten() {
        if !matches!(row["kind"].as_str(),Some("method" | "field"))
            || row["caller_method_index"].as_u64() != Some(index) {
            continue;
        }
        if calls.len() == 12 {
            partial = true;
            break;
        }
        let Some(offset) = row["offset_code_units"].as_u64() else { continue };
        let Some(target) = row["target_index"].as_u64() else { continue };
        let name: String = row["target"]["name"].as_str().unwrap_or("?").chars()
            .filter(|c| !c.is_control()).take(48).collect();
        if row["kind"] == "field" {
            let clean = |value: &Value| value.as_str().unwrap_or("?").chars()
                .filter(|c| !c.is_control()).take(80).collect::<String>();
            let owner = clean(&row["target"]["class"]);
            let ty = clean(&row["target"]["type"]);
            let opcode = row["instruction"].as_str().unwrap_or("").split_whitespace().next().unwrap_or("");
            let access = if opcode.starts_with("iget") || opcode.starts_with("sget") {"read"}
                else if opcode.starts_with("iput") || opcode.starts_with("sput") {"write"}
                else {partial = true; "access"};
            partial |= row["resolution_error"].is_string();
            calls.push(format!("+0x{offset:04x} · {access} {owner}.{name} : {ty} · field #{target}"));
        } else {
            calls.push(format!("+0x{offset:04x} → {name} · DEX #{target}"));
        }
    }
    let monitors = body["synchronization"]["operations"].as_array();
    if let Some(monitors) = monitors {
        for operation in monitors.iter().take(8) {
            let (Some(offset),Some(kind),Some(register)) = (
                operation["offset_code_units"].as_u64(), operation["operation"].as_str(), operation["register"].as_str()
            ) else {partial = true;continue};
            if !matches!(kind,"monitor-enter"|"monitor-exit") || register.len() > 8
                || !register.strip_prefix('v').is_some_and(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())) {
                partial = true;
                continue;
            }
            calls.push(format!("+0x{offset:04x} · {kind} {register}"));
        }
        partial |= monitors.len() > 8;
    }
    partial |= report["code"]["references_truncated"] == true;
    if let Some(payloads) = body["data_payloads"].as_array() {
        let arrays = payloads.iter().filter(|payload| payload["kind"] == "array-data");
        for (index, payload) in arrays.enumerate() {
            if index == 4 {
                partial = true;
                break;
            }
            let (Some(offset), Some(count), Some(width)) = (
                payload["offset_code_units"].as_u64(),
                payload["element_count"].as_u64(),
                payload["element_width"].as_u64(),
            ) else { continue };
            let sample: Vec<_> = payload["sample_raw_bits"].as_array().into_iter().flatten()
                .take(16).filter_map(Value::as_str)
                .filter(|value| value.strip_prefix("0x").is_some_and(|digits| {
                    (1..=16).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
                }))
                .collect();
            let omitted = count.saturating_sub(sample.len() as u64);
            let mut line = format!("payload@{offset} · {count} × {width} B");
            if !sample.is_empty() {
                line.push_str(" · ");
                line.push_str(&sample.join(" "));
            }
            if omitted > 0 {
                line.push_str(&format!(" … (+{omitted})"));
            }
            calls.push(line);
        }
    }
    let references = (!calls.is_empty()).then(|| calls.join("\n"));
    Some(Preview {
        title,
        text,
        kind: if pseudo { PreviewKind::Pseudo } else { PreviewKind::Instructions },
        references,
        register_code: None,
        targets: Vec::new(),
        partial,
    })
}

fn native_preview(content: &str) -> Option<Preview> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    struct Details {
        code_disassembly: Option<Value>,
        entry_disassembly: Option<Value>,
    }
    #[derive(Deserialize)]
    struct Report {
        format: String,
        path: String,
        pe_details: Option<Details>,
        elf_details: Option<Details>,
        code_disassembly: Option<Value>,
        entry_disassembly: Option<Value>,
    }
    let report: Report = serde_json::from_str(content).ok()?;
    let path = report.path;
    let details = match report.format.as_str() {
        "PE" => report.pe_details?,
        "ELF" => report.elf_details?,
        "Mach-O" => Details {
            code_disassembly: report.code_disassembly,
            entry_disassembly: report.entry_disassembly,
        },
        _ => return None,
    };
    let block = details.code_disassembly.or(details.entry_disassembly)?;
    let address = block["start_address"].as_u64()?;
    let arch = block["architecture"].as_str()?;
    let file: String = path
        .rsplit('/')
        .next()?
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let title = format!("{file} · {} · {arch} · 0x{address:x}", report.format);
    let mut lines = Vec::new();
    for row in block["instructions"].as_array()?.iter().take(64) {
        let ip = row["address"].as_u64()?;
        let mut line = format!("0x{ip:x}  {}", row["instruction"].as_str()?);
        if let Some(name) = row["import_reference"]["name"].as_str() {
            let library = row["import_reference"]["library"].as_str().unwrap_or("");
            let label: String = format!("{library}!{name}")
                .chars()
                .filter(|c| !c.is_control())
                .take(96)
                .collect();
            line.push_str(&format!("  ; {label}"));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        return None;
    }
    let mut targets = Vec::new();
    if path.starts_with("/workspace/") && !path.contains(['"', '\n', '\r']) && path.len() <= 1024 {
        for target in block["reference_trace"]["candidate_blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .take(7)
        {
            let Some(ip) = target["start_address"].as_u64() else {
                continue;
            };
            if !target["instructions"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty())
            {
                continue;
            }
            targets.push(crate::actions::MethodChoice {
                kind: "address",
                label: (targets.len() + 1).to_string(),
                command: format!("@rea \"{path}\" /addr 0x{ip:x} "),
            });
        }
    }
    Some(Preview {
        title,
        text: lines.join("\n"),
        references: None,
        kind: PreviewKind::Assembly,
        register_code: block["register_pseudocode"].as_array().and_then(|rows| {
            let lines = rows.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
            Some(lines.join("\n"))
        }),
        partial: true,
        targets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preview_kinds_have_mobile_labels() {
        let client = include_str!("mobile/web/app.js");
        for kind in [PreviewKind::Dependencies, PreviewKind::MachO, PreviewKind::DexSearch, PreviewKind::Firmware, PreviewKind::BootLayout, PreviewKind::Linux, PreviewKind::Windows, PreviewKind::RuntimeModules, PreviewKind::Android, PreviewKind::AndroidResource, PreviewKind::Bundle, PreviewKind::Source, PreviewKind::Assembly, PreviewKind::Pseudo, PreviewKind::Instructions, PreviewKind::Idmap, PreviewKind::Package] {
            let key = serde_json::to_value(kind).unwrap();
            assert!(client.contains(&format!("{}: [", key.as_str().unwrap())), "{key}");
        }
    }

    #[test]
    fn native_navigation_keeps_machine_addresses_in_the_command() {
        let report = json!({"format":"ELF","path":"/workspace/app.elf","elf_details":{"entry_disassembly":{
            "start_address":101015200,"architecture":"x86_64",
            "instructions":[{"address":101015200,"instruction":"call"}],
            "reference_trace":{"candidate_blocks":[{"start_address":101015452,"instructions":[{}]}]}
        }}});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        let [target] = view.targets.as_slice() else { panic!("expected one related block"); };
        assert_eq!(target.kind, "address");
        assert_eq!(target.label, "1");
        assert!(target.command.ends_with(&format!("/addr {:#x} ", 101015452)));
    }

    #[test]
    fn large_apk_reports_keep_the_readable_summary() {
        let report = json!({"format":"APK (ZIP directory)","dex_entry_count":4,
            "manifest":{"elements":[{"element":"manifest","attributes":{"package":"org.notes"}}]},
            "extra_analysis":"x".repeat(800_000)});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        assert_eq!(view.title, "APK · org.notes");
        assert!(view.text.contains("DEX · 4"));
    }

    #[test]
    fn displays_pe_metadata_without_a_code_preview() {
        let report = json!({"format":"PE","path":"/workspace/notes.exe","pe_details":{
            "version_info":{"ProductName":"Notas","product_version":"2.0.0.0","CompanyName":"Example"}}});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        assert!(view.kind == PreviewKind::Windows);
        assert_eq!(view.title, "Notas · 2.0.0.0");
        assert!(view.text.contains("CompanyName · Example"));
    }

    #[test]
    fn apk_overview_exposes_individual_method_errors() {
        let report = json!({"format":"APK (ZIP directory)","dex_entry_count":1,
            "manifest":{"elements":[{"element":"manifest","attributes":{"package":"org.notes"}}]},
            "dex":[{"name":"classes.dex","analysis":{"code":{"reference_scan_complete":false,"methods":[
                {"method_index":12,"code":{"error":"Invalid register pair"}}
            ]}}}]});
        let card = preview("inspect_binary",&report.to_string()).unwrap();
        assert!(card.partial);
        assert!(card.text.contains("classes.dex · #12 · Invalid register pair"));
    }

    #[test]
    fn apk_overview_marks_skipped_code_and_omitted_libraries() {
        let report = json!({"format":"APK (ZIP directory)", "dex_entry_count":2,
            "dex":[{"name":"classes.dex","analysis":{"code":{"skipped":"16 MiB"}}},
                    {"name":"classes2.dex","error":"invalid header"}],
            "native_library_count":5,"native_libraries":[{},{},{},{}],
            "manifest":{"elements":[{"element":"manifest","attributes":{"package":"org.notes"}}]}});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        assert!(view.partial);
        assert!(view.text.contains("classes.dex · 16 MiB"));
        assert!(view.text.contains("classes2.dex · invalid header"));
        assert!(view.text.contains("ELF +1"));
    }

    #[test]
    fn dex_search_distinguishes_empty_results_from_incomplete_pages() {
        let mut report = json!({"dex":"/workspace/app.dex","dex_method_query":"save",
            "search":{"matches":[],"scanned":12,"dex_start":0}});
        let card = dex_search_preview(&report).unwrap();
        assert!(!card.partial && card.title.contains("0 / 12"));
        report["search"]["next_dex_start"] = json!(42);
        assert!(dex_search_preview(&report).unwrap().partial);
        report["search"]["next_dex_start"] = Value::Null;
        report["search"]["dex_start"] = json!(42);
        assert!(dex_search_preview(&report).unwrap().partial);
    }

    #[test]
    fn apk_card_uses_selected_label_and_only_requested_permissions() {
        let mut report = json!({"format":"APK (ZIP directory)", "dex_entry_count":2,
            "manifest":{"elements":[
                {"element":"manifest","attributes":{"package":"org.notes","versionName":"1.3","versionCode":4}},
                {"element":"uses-sdk","attributes":{"minSdkVersion":24,"targetSdkVersion":35}},
                {"element":"application","attributes":{"label":"@0x7f010000"},"resource_references":[
                    {"id":"0x7f010000","attribute":"label","resolved_default":"Notes","selected_value":"Notas"}]},
                {"element":"permission","attributes":{"name":"org.notes.INTERNAL"}},
                {"element":"uses-permission","attributes":{"name":"android.permission.CAMERA"}},
                {"element":"uses-permission-sdk-23","attributes":{"name":"android.permission.CAMERA"}}
            ]}});
        let card = |r: &Value| preview("inspect_binary", &r.to_string()).unwrap();
        let view = card(&report);
        assert!(view.kind == crate::rea::method_view::PreviewKind::Android && !view.partial);
        assert_eq!(view.title, "APK · Notes");
        assert!(view.text.contains("DEX · 2") && view.text.contains("targetSdkVersion · 35"));
        assert_eq!(view.text.matches("CAMERA").count(), 1);
        assert!(!view.text.contains("INTERNAL"));
        report["manifest"]["resource_resolution"] = json!({"requested_configuration_hex":"00"});
        assert_eq!(card(&report).title, "APK · Notas");
        report["manifest"]["elements"][2]["resource_references"][0]["selected_value"] = Value::Null;
        assert_eq!(card(&report).title, "APK · org.notes");
        assert!(card(&report).partial);
    }

    #[test]
    fn method_cards_display_bounded_monitor_positions() {
        let operation = json!({"operation":"monitor-enter","register":"v1","offset_code_units":31});
        let mut report = json!({"dex":"classes.dex","dex_method_index":0,"code":{"methods":[
            {"method_index":0,"name":"save","code":{"complete":true,"decoded_all":true,
            "pseudocode":["dex::monitor_enter(v1);","return;"],"synchronization":{"operations":[operation]}}}
        ]}});
        let card = preview("inspect_binary",&report.to_string()).unwrap();
        assert_eq!(card.references.as_deref(),Some("+0x001f · monitor-enter v1"));
        report["code"]["methods"][0]["code"]["synchronization"]["operations"] = json!(vec![operation;9]);
        let card = preview("inspect_binary",&report.to_string()).unwrap();
        assert!(card.partial);
        assert_eq!(card.references.unwrap().lines().count(),8);
    }

    #[test]
    fn dex_call_sites_preserve_offsets_and_flag_partial_lists() {
        let mut report = json!({"dex":"classes2.dex","dex_method_index":4,"code":{"methods":[
            {"method_index":4,"name":"edit","code":{"complete":true,"decoded_all":true,
             "pseudocode":["save();"]}}
        ]}});
        let call = |caller: u32, offset: u32| json!({"kind":"method","caller_method_index":caller,
            "target_index":7,"target":{"name":"save"},"offset_code_units":offset});
        report["code"]["references"] = json!([call(4, 3), call(2, 4), call(4, 31)]);
        let card = || preview("inspect_binary", &report.to_string()).unwrap();
        assert!(!card().partial);
        assert_eq!(card().references.as_deref(), Some("+0x0003 → save · DEX #7\n+0x001f → save · DEX #7"));
        report["code"]["references"] = json!((0..13).map(|offset| call(4, offset)).collect::<Vec<_>>());
        let truncated = preview("inspect_binary", &report.to_string()).unwrap();
        assert!(truncated.partial);
        assert_eq!(truncated.references.unwrap().lines().count(), 12);
    }

    #[test]
    fn method_cards_show_bounded_field_reads_writes_and_resolution_failures() {
        let field = |offset, instruction| json!({"kind":"field","caller_method_index":4,
            "target_index":9,"target":{"name":"notes\n","class":"LNotes;","type":"J"},
            "instruction":instruction,"offset_code_units":offset});
        let mut report = json!({"dex":"classes.dex","dex_method_index":4,"code":{"methods":[
            {"method_index":4,"name":"save","code":{"complete":true,"decoded_all":true,
            "pseudocode":["return;"]}}
        ],"references":[field(2,"iget-wide v0, v2, field@9"),field(4,"sput-wide v0, field@9")]}});
        let card = preview("inspect_binary",&report.to_string()).unwrap();
        assert!(!card.partial);
        assert_eq!(card.references.unwrap(),"+0x0002 · read LNotes;.notes : J · field #9\n+0x0004 · write LNotes;.notes : J · field #9");
        report["code"]["references"][0]["target"] = Value::Null;
        report["code"]["references"][0]["resolution_error"] = json!("Invalid field index");
        assert!(preview("inspect_binary",&report.to_string()).unwrap().partial);
        report["code"]["references"] = json!((0..13).map(|n| field(n,"iget v0, v1, field@9")).collect::<Vec<_>>());
        let card = preview("inspect_binary",&report.to_string()).unwrap();
        assert!(card.partial);
        assert_eq!(card.references.unwrap().lines().count(),12);
    }

    #[test]
    fn falls_back_to_partial_instructions_and_rejects_mismatched_reports() {
        let mut report = json!({"dex":"classes.dex","dex_method_index":4,"code":{"methods":[
            {"method_index":4,"name":"save","code":{"complete":false,"decoded_all":false,
             "pseudocode":["unreliable"],"instructions":[{"offset_code_units":10,"instruction":"return v0"}]}}
        ]}});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        assert!(view.kind == PreviewKind::Instructions && view.partial);
        assert_eq!(view.text, "000a  return v0");
        report["code"]["methods"][0]["code"]["instructions"][0] = json!({
            "offset_code_units":10,"instruction":"packed-switch v0, payload@20",
            "switch":{"default_code_units":13,"cases":[{"key":-3,"target_code_units":15}]}
        });
        let view = preview("inspect_binary",&report.to_string()).unwrap();
        assert!(view.text.contains("default → 000d"));
        assert!(view.text.contains("-3 → 000f"));
        report["dex_method_index"] = json!(3);
        assert!(preview("inspect_binary", &report.to_string()).is_none());
    }
}

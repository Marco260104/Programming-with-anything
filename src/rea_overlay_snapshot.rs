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

fn read_map(ws: &Workspace, path: &str, name: &str) -> Result<Value, String> {
    let file = ws.resolve(path)?;
    if !file.is_file() {
        return Err("missing".into());
    }
    let mut file = std::fs::File::open(file).map_err(|_| "unreadable")?;
    let size = file.metadata().map_err(|_| "unreadable")?.len();
    let output = crate::rea::idmap::inspect(&mut file, size, path)?;
    let map: Value = serde_json::from_str(&output).map_err(|e| e.to_string())?;
    let expected = name.split_once(':').map_or("", |(_, suffix)| suffix);
    if map["overlay_name"] != expected || map["body"]["status"] != "parsed" {
        return Err("incomplete or mismatched idmap".into());
    }
    Ok(map)
}

fn resolve_candidates(table: &[u8], rows: &mut [Value], config: Option<&str>) -> Result<(), String> {
    let refs: Vec<_> = rows.iter().filter_map(|row| row["mapping"]["overlay_id"].as_str())
        .map(|id| json!({"id":id})).collect();
    if refs.is_empty() {
        return Ok(());
    }
    let mut query = json!({"elements":[{"resource_references":refs}]});
    crate::rea::resources::resolve_tables_mapped(&[table], &mut query, config, &[])?;
    let direct = rows.iter_mut().filter(|row| row["mapping"]["overlay_id"].is_string());
    for (row, item) in direct.zip(query["elements"][0]["resource_references"].as_array().into_iter().flatten()) {
        let key = if config.is_some() { "selected_value" } else { "resolved_default" };
        let value = &item[key];
        if value.is_null() {
            row["candidate_error"] = item["selection_error"].as_str()
                .or_else(|| item["unresolved"].as_str()).unwrap_or("No matching overlay value").into();
        } else if value.to_string().len() > 1024 {
            row["candidate_error"] = json!("Overlay value exceeds preview limit");
        } else {
            row["candidate_value"] = value.clone();
            row["candidate_source"] = json!(key);
        }
    }
    Ok(())
}

fn correlate(ws: &Workspace, path: &str, manifest: &Value, snapshot: &mut Value) {
    let ids: HashSet<&str> = manifest["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| e["resource_references"].as_array().into_iter().flatten())
        .filter_map(|r| r["id"].as_str())
        .collect();
    if ids.is_empty() {
        return;
    }
    let mut coverage = Vec::new();
    let mut matches = Vec::new();
    let mut partial = snapshot["enabled_count"].as_u64().unwrap_or(0) > 8
        || snapshot["unknown_count"] != 0
        || manifest["truncated"] == true;
    for (index, name) in snapshot["enabled_highest_first"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(8)
        .enumerate()
    {
        let file = format!("{path}/{}.idmap", name.replace(':', "@"));
        let map = match read_map(ws, &file, name) {
            Ok(map) => map,
            Err(error) => {
                partial = true;
                let status = if error == "missing" {
                    "missing"
                } else {
                    "invalid_or_unavailable"
                };
                coverage.push(json!({"overlay":name,"status":status}));
                continue;
            }
        };
        let crc = &manifest["idmap_crc"];
        let problem = if !crc["computed"].is_string() {
            Some("target_crc_unavailable")
        } else if crc["manifest_matches"] != true || crc["table_matches"] != true {
            Some("target_zip_crc_mismatch")
        } else if map["target_crc"] != crc["computed"] {
            Some("target_crc_mismatch")
        } else {
            None
        };
        if let Some(status) = problem {
            partial = true;
            coverage.push(json!({"overlay":name,"status":status,"expected":map["target_crc"]}));
            continue;
        }
        let package = name.split(':').next().unwrap_or_default();
        let check = ws.resolve(&format!("{path}/{package}.apk"))
            .map_err(|_| "overlay_unavailable")
            .and_then(|apk| {
                if !apk.try_exists().map_err(|_| "overlay_unavailable")? {
                    return Ok(None);
                }
                crate::rea::check_overlay(&apk, package, snapshot["target"].as_str().unwrap_or_default(),
                    map["overlay_crc"].as_str().ok_or("overlay_crc_unavailable")?).map(Some)
            });
        let table = match check {
            Ok(state) => state,
            Err(status) => {
                partial = true;
                coverage.push(json!({"overlay":name,"status":status,"target_crc_match":true}));
                continue;
            }
        };
        let overlay_check = if table.is_some() { "matched" } else { "not_supplied" };
        let start = matches.len();
        let body = &map["body"];
        partial |= body["truncated"] == true;
        coverage.push(json!({"overlay":name,"status":"parsed","overlay_apk":overlay_check,"target_crc_match":true,"truncated":body["truncated"]}));
        for field in ["target_mappings", "inline_values"] {
            for row in body[field].as_array().into_iter().flatten() {
                let Some(id) = row["target_id"].as_str().filter(|id| ids.contains(id)) else {
                    continue;
                };
                if matches.len() == 64 {
                    partial = true;
                    break;
                }
                matches.push(
                    json!({"priority_rank":index+1,"overlay":name,"mapping":row,"resource":id}),
                );
            }
        }
        if let Some(table) = table {
            let config = manifest["resource_resolution"]["requested_configuration_hex"].as_str();
            let rows = &mut matches[start..];
            if let Err(error) = resolve_candidates(&table, rows, config) {
                partial = true;
                if let Some(entry) = coverage.last_mut() {
                    entry["resolution_error"] = json!(error);
                }
            }
            partial |= rows.iter().any(|row| row["candidate_error"].is_string());
        }
    }
    snapshot["manifest_mappings"] = json!({
        "maps":coverage,"matches":matches,"partial":partial,
        "scope":"Ordered candidates by snapshot rank. Target CRC matched. See overlay_apk for optional CRC and package checks. Authenticity, configuration applicability and effective values remain unverified."
    });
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
    correlate(ws, &format!("{path}.d"), &report["manifest"], &mut snapshot);
    snapshot["source"] = json!(path);
    report["overlay_snapshot"] = snapshot;
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

#[test]
fn maps_only_enabled_manifest_resources_in_snapshot_order() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::new(dir.path()).unwrap();
    let apk = dir.path().join("Notes.apk");
    std::fs::write(&apk, []).unwrap();
    std::fs::write(
        dir.path().join("Notes.apk.overlays"),
        "org.notes\n[x] low\n[ ] off\n[x] org.example\n",
    )
    .unwrap();
    let folder = dir.path().join("Notes.apk.overlays.d");
    std::fs::create_dir(&folder).unwrap();
    for (name, mapped) in [
        ("low", 0x7f020001),
        ("org.example", 0x7f010000),
        ("off", 0x7f020003),
    ] {
        let mut bytes = Vec::new();
        for word in [
            0x504d4449u32,
            10,
            1,
            2,
            3,
            1,
            0,
            0,
            0,
            0,
            2,
            0,
            0,
            0,
            0,
            0,
            0x7f010001,
            0x7f010002,
            mapped,
            0x7f020004,
            0,
        ] {
            bytes.extend(word.to_le_bytes());
        }
        std::fs::write(folder.join(format!("{name}.idmap")), bytes).unwrap();
    }
    let run = || {
        let input = json!({"format":"APK (ZIP directory)","manifest":{"idmap_crc":{"computed":"0x00000001","manifest_matches":true,"table_matches":true},"elements":[{"element":"manifest","attributes":{"package":"org.notes"}},
            {"resource_references":[{"id":"0x7f010001"}]}]}});
        let resolved = ws.resolve("/workspace/Notes.apk").unwrap();
        let result = attach(&ws, &resolved, input.to_string()).unwrap();
        let card = crate::rea::method_view::preview("inspect_binary", &result).unwrap();
        assert!(card.text.contains("#2 · 0x7f010001 → 0x7f020001"));
        assert_eq!(card.partial, !card.text.contains("#1 · 0x7f010001 → 0x7f010000"));
        let parsed: Value = serde_json::from_str(&result).unwrap();
        let mappings = &parsed["overlay_snapshot"]["manifest_mappings"];
        if mappings["maps"][0]["overlay_apk"] == "matched" {
            assert!(card.text.contains(r#"0x7f010000 · "Demo""#));
        }
        mappings.clone()
    };
    let result = run();
    assert_eq!(result["matches"].as_array().unwrap().len(), 2);
    assert_eq!(result["matches"][0]["overlay"], "org.example");
    assert_eq!(result["matches"][0]["mapping"]["overlay_id"], "0x7f010000");
    assert_eq!(result["matches"][1]["overlay"], "low");
    assert_eq!(result["partial"], false);
    assert_eq!(result["maps"][0]["overlay_apk"], "not_supplied");
    std::fs::write(folder.join("org.example.apk"), b"bad").unwrap();
    let invalid = run();
    assert_eq!(invalid["maps"][0]["status"], "overlay_invalid_zip");
    assert_eq!(invalid["matches"][0]["priority_rank"], 2);
    let (overlay, crc) = crate::rea::sample_overlay();
    let mut valid = std::fs::read(folder.join("org.example.idmap")).unwrap();
    valid[12..16].copy_from_slice(&crc.to_le_bytes());
    std::fs::write(folder.join("org.example.idmap"), valid).unwrap();
    std::fs::write(folder.join("org.example.apk"), overlay).unwrap();
    let matched = run();
    assert_eq!(matched["matches"][0]["candidate_value"], "Demo");
    assert_eq!(matched["maps"][0]["overlay_apk"], "matched");
    assert_eq!(matched["partial"], false);
    let mut stale = std::fs::read(folder.join("org.example.idmap")).unwrap();
    stale[8] ^= 1;
    std::fs::write(folder.join("org.example.idmap"), stale).unwrap();
    let stale_result = run();
    assert_eq!(stale_result["maps"][0]["status"], "target_crc_mismatch");
    assert_eq!(stale_result["matches"].as_array().unwrap().len(), 1);
    std::fs::write(folder.join("org.example.idmap"), b"bad").unwrap();
    let result = run();
    assert_eq!(result["partial"], true);
    assert_eq!(result["matches"][0]["priority_rank"], 2);
    assert_eq!(result["maps"][0]["status"], "invalid_or_unavailable");
}

#[test]
fn overlay_values_preserve_order_and_skip_inline_rows() {
    let mut rows = [
        json!({"mapping":{"overlay_id":"0x7f010001"}}),
        json!({"mapping":{"text":"Inline"}}),
        json!({"mapping":{"overlay_id":"0x7f010000"}}),
    ];
    let table = crate::rea::resources::sample_table();
    resolve_candidates(&table, &mut rows, None).unwrap();
    assert!(rows[0]["candidate_error"].is_string());
    assert!(rows[1].get("candidate_value").is_none());
    assert_eq!(rows[2]["candidate_value"], "Demo");
    assert_eq!(rows[2]["candidate_source"], "resolved_default");
    assert!(resolve_candidates(&[], &mut rows, None).is_err());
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

use super::{valid_dex_entry, MethodChoice};
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn collect(content: &str) -> Vec<MethodChoice> {
    if content.len() > 512 * 1024 {
        return Vec::new();
    }
    let Ok(report) = serde_json::from_str::<Value>(content) else {
        return Vec::new();
    };
    let Some(path) = report["path"].as_str().or_else(|| report["dex"].as_str()) else {
        return Vec::new();
    };
    if !path.starts_with("/workspace/")
        || path.len() > 1024
        || path.contains('"')
        || path.chars().any(char::is_control)
    {
        return Vec::new();
    }
    let apk = path.to_ascii_lowercase().ends_with(".apk");
    if !apk && !path.to_ascii_lowercase().ends_with(".dex") {
        return Vec::new();
    }
    let mut choices = Vec::new();
    let mut seen = HashSet::new();
    let mut links = 0;
    let groups = report["dex"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| Some((entry["name"].as_str()?, &entry["analysis"]["code"])))
        .chain(std::iter::once((
            report["dex"].as_str().unwrap_or(path),
            &report["code"],
        )));
    for (source, code) in groups {
        if apk && !valid_dex_entry(source) {
            continue;
        }
        for row in code["references"].as_array().into_iter().flatten() {
            if row["kind"] != "method" {
                continue;
            }
            let Some(caller) = row["caller_method_index"].as_u64().filter(|n| *n <= 65535) else {
                continue;
            };
            let (link, dest) = if let Some(dest) = row["declared_method"]["dex"].as_str() {
                (&row["declared_method"], dest)
            } else {
                (&row["same_class_definition"], source)
            };
            let Some(index) = link["method_index"].as_u64().filter(|n| *n <= 65535) else {
                continue;
            };
            if link["has_code"] != true
                || (apk && !valid_dex_entry(dest))
                || (!apk && dest != path)
                || (source == dest && caller == index)
                || !seen.insert((source, caller, dest, index))
            {
                continue;
            }
            let suffix = if apk {
                format!(" {dest}")
            } else {
                String::new()
            };
            let clean = |v: &Value| {
                v.as_str()
                    .unwrap_or("?")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(32)
                    .collect::<String>()
            };
            let from = clean(&row["caller_method"]);
            let to = clean(&row["target"]["name"]);
            choices.push(MethodChoice {
                kind: "dex_call",
                label: format!("{from} #{caller} → {to} #{index}{suffix}"),
                command: format!("@rea \"{path}\" /dex {index}{suffix} "),
            });
            if report["dex_method_index"].is_null() {
                if let Some(offset) = row["offset_code_units"]
                    .as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                {
                    let entry = if apk {
                        format!(" {source}")
                    } else {
                        String::new()
                    };
                    choices.push(MethodChoice {
                        kind: "dex_caller",
                        label: format!("{from} #{caller}{entry} · +0x{offset:04x} → {to}"),
                        command: format!("@rea \"{path}\" /dex {caller}{entry} "),
                    });
                }
            }
            links += 1;
            if links == 8 {
                return choices;
            }
        }
    }
    choices
}

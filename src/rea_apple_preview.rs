use super::{Preview, PreviewKind};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Binary {
    format: String,
    machine: Option<String>,
    bits: Option<u32>,
    load_command_count: Option<u32>,
    truncated: bool,
    architecture_count: Option<usize>,
    #[serde(default)]
    slices: Vec<Slice>,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    dependency_scan_partial: bool,
}

#[derive(Deserialize)]
struct Library {
    path: String,
    #[serde(default)]
    archive_candidates: Vec<String>,
    #[serde(default)]
    duplicate_archive_path: bool,
    #[serde(default)]
    candidates_truncated: bool,
}

#[derive(Deserialize)]
struct Slice {
    cpu_matches_header: Option<bool>,
    analysis: Option<Binary>,
    analysis_error: Option<String>,
}

#[derive(Deserialize)]
struct Candidate {
    path: String,
    binary: Option<Binary>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Report {
    format: String,
    metadata: Value,
    selected_component: Option<String>,
    #[serde(default)]
    bundles: Vec<String>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    candidates: Vec<Candidate>,
}

fn reason(message: Option<&str>) -> String {
    message
        .unwrap_or("?")
        .chars()
        .filter(|c| !c.is_control())
        .take(96)
        .collect()
}

fn header(info: &Binary, lines: &mut Vec<String>) -> bool {
    let (Some(machine), Some(bits), Some(count)) =
        (&info.machine, info.bits, info.load_command_count)
    else {
        lines.push("× Mach-O".into());
        return true;
    };
    lines.push(format!("Mach-O · {machine} · {bits} bit · LC {count}"));
    let mut partial = info.truncated || machine == "unknown" || info.dependency_scan_partial;
    let visible = info
        .libraries
        .iter()
        .filter(|lib| !lib.archive_candidates.is_empty() || lib.duplicate_archive_path)
        .chain(
            info.libraries
                .iter()
                .filter(|lib| lib.archive_candidates.is_empty() && !lib.duplicate_archive_path),
        );
    for lib in visible.take(6) {
        let path = reason(Some(&lib.path));
        lines.push(format!("• {path}"));
        if lib.duplicate_archive_path {
            lines.push("× ZIP".into());
        }
        for candidate in &lib.archive_candidates {
            lines.push(format!("  ZIP · {}", reason(Some(candidate))));
        }
        partial |= lib.duplicate_archive_path
            || lib.candidates_truncated
            || lib.path.len() > 96
            || lib.archive_candidates.iter().any(|v| v.len() > 96);
    }
    if info.libraries.len() > 6 {
        lines.push(format!("… +{}", info.libraries.len() - 6));
        partial = true;
    }
    partial
}

fn binary_lines(binary: &Binary, lines: &mut Vec<String>) -> bool {
    if binary.format == "Mach-O" {
        return header(binary, lines);
    }
    let slices = &binary.slices;
    let mut partial =
        binary.truncated || binary.architecture_count != Some(slices.len()) || slices.is_empty();
    for (i, slice) in slices.iter().take(16).enumerate() {
        if let Some(info) = &slice.analysis {
            partial |= header(info, lines);
            if slice.cpu_matches_header == Some(false) {
                lines.push(format!("× CPU · #{} ≠ Mach-O", i + 1));
                partial = true;
            }
        } else {
            lines.push(format!(
                "× Mach-O · #{} · {}",
                i + 1,
                reason(slice.analysis_error.as_deref())
            ));
            partial = true;
        }
    }
    partial || slices.len() > 16
}

pub(super) fn standalone(content: &str) -> Option<Preview> {
    let binary = serde_json::from_str::<Binary>(content).ok()?;
    let title = match binary.format.as_str() {
        "Mach-O" => format!("Mach-O · {}", binary.machine.as_deref()?),
        "Universal Mach-O" => format!("Universal Mach-O · {}", binary.architecture_count?),
        _ => return None,
    };
    let mut lines = Vec::new();
    let partial = binary_lines(&binary, &mut lines);
    Some(Preview {
        title,
        text: lines.join("\n"),
        partial,
        kind: PreviewKind::MachO,
        references: None,
        register_code: None,
        targets: Vec::new(),
    })
}
pub(super) fn bundle(content: &str) -> Option<Preview> {
    let report: Report = serde_json::from_str(content).ok()?;
    if !matches!(report.format.as_str(), "IPA" | "macOS app") {
        return None;
    }
    let mac = report.format == "macOS app";
    let platform = if mac { "macOS" } else { "IPA" };
    let bundles = report.metadata.as_object()?;
    let mut sections = Vec::new();
    let mut title = None;
    let mut partial =
        report.truncated || report.bundles.iter().any(|key| !bundles.contains_key(key));
    let apps = bundles.iter().filter(|(name, _)| !name.ends_with(".appex"));
    let plugins = bundles.iter().filter(|(name, _)| name.ends_with(".appex"));
    for (folder, fields) in apps.chain(plugins).take(16) {
        if let Some(error) = fields["error"].as_str() {
            partial = true;
            sections.push(format!("× {folder} · {}", reason(Some(error))));
            continue;
        }
        let get = |key: &str| fields[key].as_str().filter(|v| !v.trim().is_empty());
        let name = get("CFBundleDisplayName")
            .or_else(|| get("CFBundleName"))
            .or_else(|| get("CFBundleExecutable"))
            .unwrap_or(folder);
        if !folder.ends_with(".appex") || report.selected_component.as_ref() == Some(folder) {
            title.get_or_insert_with(|| format!("{platform} · {name}"));
        }
        let mut lines = vec![format!("{name} · {folder}")];
        if let Some(point) = get("NSExtensionPointIdentifier") {
            lines.push(format!("NSExtension · {point}"));
        } else if folder.ends_with(".appex") {
            partial = true;
        }
        if let Some(id) = get("CFBundleIdentifier") {
            lines.push(id.to_owned());
        }
        let mut version = get("CFBundleShortVersionString").unwrap_or("").to_owned();
        if let Some(build) = get("CFBundleVersion") {
            version.push_str(&format!(" ({build})"));
        }
        if !version.is_empty() {
            lines.push(version.trim().to_owned());
        }
        if mac {
            if let Some(os) = get("LSMinimumSystemVersion") {
                lines.push(format!("macOS ≥ {os}"));
            }
        } else if let Some(os) = get("MinimumOSVersion") {
            lines.push(format!("iOS ≥ {os}"));
        }
        if let Some(exe) = get("CFBundleExecutable") {
            lines.push(format!("CFBundleExecutable · {exe}"));
        }
        if !mac {
            let target = format!("Payload/{folder}/{}", get("CFBundleExecutable")?);
            match report.candidates.iter().find(|item| item.path == target) {
                Some(Candidate {
                    binary: Some(binary),
                    ..
                }) => partial |= binary_lines(binary, &mut lines),
                Some(item) => {
                    lines.push(format!("× Mach-O · {}", reason(item.error.as_deref())));
                    partial = true;
                }
                None => {
                    lines.push(
                        if fields["present"] == true {
                            "… Mach-O"
                        } else {
                            "× CFBundleExecutable"
                        }
                        .into(),
                    );
                    partial = true;
                }
            }
        }
        partial |= fields["present"] != true
            || fields["usage_keys_truncated"] == true
            || fields["declarations_partial"] == true;
        for key in [
            "CFBundleSupportedPlatforms",
            "UIBackgroundModes",
            "CFBundleURLSchemes",
        ] {
            if let Some(items) = fields[key].as_array() {
                let values = items
                    .iter()
                    .take(8)
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>();
                partial |= items.len() > values.len();
                lines.push(format!("{key} · {}", values.join(", ")));
            }
        }
        for key in fields["usage_keys"]
            .as_array()
            .into_iter()
            .flatten()
            .take(32)
            .filter_map(Value::as_str)
        {
            lines.push(format!("• {key}"));
        }
        sections.push(lines.join("\n"));
    }
    Some(Preview {
        title: title?,
        text: sections.join("\n\n"),
        kind: PreviewKind::Bundle,
        partial,
        references: None,
        register_code: None,
        targets: Vec::new(),
    })
}

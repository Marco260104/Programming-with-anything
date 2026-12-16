use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

fn read_at(file: &mut (impl Read + Seek), offset: u64, bytes: &mut [u8]) -> Result<(), String> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    file.read_exact(bytes)
        .map_err(|e| format!("Truncated file: {e}"))
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn dex_string(file: &mut (impl Read + Seek), size: u64, start: u64) -> Result<String, String> {
    if start >= size { return Err("Invalid DEX string offset".into()); }
    let mut data = vec![0; (size - start).min(1542) as usize];
    read_at(file, start, &mut data)?;
    super::dex_refs::decode_string(&data)
}

fn dex_class_names(
    file: &mut (impl Read + Seek),
    size: u64,
    header: &[u8],
) -> Result<Value, String> {
    let class_count = le32(header, 96);
    let type_count = le32(header, 64);
    let string_count = le32(header, 56);
    let mut names = Vec::new();
    for index in 0..class_count.min(200) {
        let mut word = [0u8; 4];
        read_at(
            file,
            u64::from(le32(header, 100)) + u64::from(index) * 32,
            &mut word,
        )?;
        let class_type = le32(&word, 0);
        if class_type >= type_count {
            return Err("Class type index is out of bounds".into());
        }
        read_at(
            file,
            u64::from(le32(header, 68)) + u64::from(class_type) * 4,
            &mut word,
        )?;
        let descriptor = le32(&word, 0);
        if descriptor >= string_count {
            return Err("Class descriptor index is out of bounds".into());
        }
        read_at(
            file,
            u64::from(le32(header, 60)) + u64::from(descriptor) * 4,
            &mut word,
        )?;
        let start = u64::from(le32(&word, 0));
        let descriptor = dex_string(file, size, start)?;
        names.push(json!({"class_index":index,"descriptor":descriptor}));
    }
    Ok(json!({"entries":names,"total":class_count,"truncated":class_count > 200}))
}

pub fn dex(file: &mut (impl Read + Seek), size: u64, display: &str) -> Result<String, String> {
    dex_report(file, size, display, true, None)
}

pub(super) fn dex_report(file: &mut (impl Read + Seek), size: u64, display: &str, standalone: bool, method: Option<super::DexQuery<'_>>) -> Result<String, String> {
    let report = dex_value(file, size, display, standalone, method)?;
    if method.is_some() {
        Ok(report.to_string())
    } else {
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
    }
}

fn dex_value(file: &mut (impl Read + Seek), size: u64, display: &str, standalone: bool, method: Option<super::DexQuery<'_>>) -> Result<Value, String> {
    let mut header = [0u8; 112];
    read_at(file, 0, &mut header)?;
    if &header[..4] != b"dex\n" || !header[4..7].iter().all(u8::is_ascii_digit) || header[7] != 0 {
        return Err("Invalid DEX version signature.".into());
    }
    if le32(&header, 40) != 0x12345678
        || le32(&header, 36) != 112
        || u64::from(le32(&header, 32)) != size
    {
        return Err("Unsupported or malformed DEX header, byte order, or file size.".into());
    }
    let mut tables = serde_json::Map::new();
    for (name, index, width) in [
        ("strings", 56, 4),
        ("types", 64, 4),
        ("prototypes", 72, 12),
        ("fields", 80, 8),
        ("methods", 88, 8),
        ("classes", 96, 32),
    ] {
        let count = le32(&header, index);
        let offset = le32(&header, index + 4);
        let end = u64::from(offset) + u64::from(count) * width;
        if (count > 0 && (offset < 112 || end > size)) || (count == 0 && offset != 0) {
            return Err(format!("Invalid DEX {name} table bounds."));
        }
        tables.insert(name.into(), json!({"count":count,"offset":offset}));
    }
    if let Some(query) = method {
        if size > 16 * 1024 * 1024 {
            return Err("DEX exceeds the 16 MiB code inspection limit".into());
        }
        let code = super::dex_code::inspect_selected(file, size, &header, Some(query))?;
        return Ok(match query {
            super::DexQuery::Batch(..) => return Err("Batch search requires an APK".into()),
            super::DexQuery::Index(index) => json!({"dex":display,"dex_method_index":index,"code":code}),
            super::DexQuery::Search(text, _) => json!({"dex":display,"dex_method_query":text,"search":code}),
        });
    }
    let mut strings = Vec::<Value>::new();
    let mut decoded_strings = Vec::<Value>::new();
    let count = le32(&header, 56).min(40);
    let offset = u64::from(le32(&header, 60));
    for index in 0..count {
        let mut pointer = [0u8; 4];
        read_at(file, offset + u64::from(index) * 4, &mut pointer)?;
        let start = u64::from(le32(&pointer, 0));
        if start >= size { return Err("Invalid DEX string offset.".into()); }
        match dex_string(file, size, start) {
            Ok(text) => {
                if text.is_ascii() { strings.push(json!({"index":index,"text":text})); }
                decoded_strings.push(json!({"index":index,"text":text}));
            }
            Err(error) => decoded_strings.push(json!({"index":index,"error":error})),
        }
    }
    let class_names =
        dex_class_names(file, size, &header).unwrap_or_else(|error| json!({"error":error}));
    let mut code = super::dex_code::inspect(file, size, &header)?;
    if standalone { super::dex_links::link(vec![(display, &mut code)]); }
    let mut report = json!({"path":display,"format":"Android DEX","version":String::from_utf8_lossy(&header[4..7]),
        "size_bytes":size,"strings_truncated":le32(&header,56)>count,
        "limitations":"Checksums and complete bytecode semantics are not validated; only a limited instruction subset can be reconstructed. String and class previews are bounded; isolated UTF-16 surrogates are reported as errors."});
    report["tables"] = Value::Object(tables);
    report["ascii_strings"] = Value::Array(strings);
    report["strings"] = Value::Array(decoded_strings);
    report["class_names"] = class_names;
    report["code"] = code;
    Ok(report)
}

fn zip_entry(
    file: &mut File,
    entry: &[u8],
    central_offset: u32,
    expected_name: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::new();
    copy_zip_entry(file, entry, central_offset, expected_name, limit, &mut decoded)?;
    Ok(decoded)
}

fn copy_zip_entry(
    file: &mut File,
    entry: &[u8],
    central_offset: u32,
    expected_name: &str,
    limit: usize,
    output: &mut impl std::io::Write,
) -> Result<u64, String> {
    let flags = le16(entry, 8);
    let method = le16(entry, 10);
    let compressed = le32(entry, 20) as usize;
    let expanded = le32(entry, 24) as usize;
    let local_offset = u64::from(le32(entry, 42));
    if flags & 1 != 0 || compressed > limit || expanded > limit {
        return Err(format!(
            "Encrypted entry or entry exceeds {limit} byte limit"
        ));
    }
    let mut local = [0u8; 30];
    read_at(file, local_offset, &mut local)?;
    if &local[..4] != b"PK\x03\x04" || le16(&local, 8) != method || le16(&local, 6) != flags {
        return Err("Invalid local ZIP header".into());
    }
    let name_length = le16(&local, 26) as usize;
    let extra = le16(&local, 28) as usize;
    let data_offset = local_offset + 30 + name_length as u64 + extra as u64;
    if data_offset + compressed as u64 > u64::from(central_offset)
        || name_length != expected_name.len()
    {
        return Err("Invalid ZIP bounds".into());
    }
    let mut name = vec![0u8; name_length];
    read_at(file, local_offset + 30, &mut name)?;
    if name != expected_name.as_bytes() {
        return Err("ZIP header name mismatch".into());
    }
    file.seek(SeekFrom::Start(data_offset)).map_err(|e| e.to_string())?;
    let mut source = file.take(compressed as u64);
    let written = match method {
        0 if compressed == expanded => std::io::copy(&mut source, output),
        0 => return Err("Stored ZIP entry sizes disagree".into()),
        8 => {
            let decoder = flate2::read::DeflateDecoder::new(source);
            std::io::copy(&mut decoder.take(expanded as u64 + 1), output)
        }
        _ => return Err(format!("Unsupported ZIP compression method {method}")),
    }.map_err(|e| format!("Cannot stream ZIP entry: {e}"))?;
    if written != expanded as u64 {
        return Err("Decompressed size does not match the ZIP directory".into());
    }
    Ok(written)
}

struct ArchiveBudget(usize);

impl ArchiveBudget {
    fn new() -> Self {
        Self(256 * 1024 * 1024)
    }

    fn open(&mut self, file: &mut File, entry: &[u8], offset: u32, name: &str) -> Result<(File, u64), String> {
        let limit = self.0.min(128 * 1024 * 1024);
        let cost = le32(entry, 24).max(le32(entry, 20)) as usize;
        if cost > limit {
            return Err(format!("Archive member exceeds remaining {limit} byte limit"));
        }
        self.0 -= cost;
        let mut reader = tempfile::tempfile().map_err(|e| e.to_string())?;
        let size = copy_zip_entry(file, entry, offset, name, limit, &mut reader)?;
        reader.rewind().map_err(|e| e.to_string())?;
        Ok((reader, size))
    }
}

fn resource_archive(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot open resource APK: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() < 22 {
        return Err("Resource APK must be a regular ZIP file".into());
    }
    let size = metadata.len();
    let tail_size = size.min(65_557) as usize;
    let mut tail = vec![0; tail_size];
    read_at(&mut file, size - tail_size as u64, &mut tail)?;
    let end = (0..=tail_size - 22)
        .rev()
        .find(|&i| {
            &tail[i..i + 4] == b"PK\x05\x06"
                && i + 22 + usize::from(le16(&tail, i + 20)) == tail_size
        })
        .ok_or("ZIP end record not found")?;
    let count = le16(&tail, end + 10);
    let directory_size = le32(&tail, end + 12);
    let directory_offset = le32(&tail, end + 16);
    if le16(&tail, end + 4) != 0
        || le16(&tail, end + 6) != 0
        || le16(&tail, end + 8) != count
        || count > 4096
        || directory_size > 1024 * 1024
        || directory_offset == u32::MAX
        || u64::from(directory_offset) + u64::from(directory_size)
            > size - tail_size as u64 + end as u64
    {
        return Err("Unsupported or invalid resource APK directory".into());
    }
    let mut directory = vec![0; directory_size as usize];
    read_at(&mut file, u64::from(directory_offset), &mut directory)?;
    let mut cursor = 0;
    let mut found = None;
    for _ in 0..count {
        if cursor + 46 > directory.len() || &directory[cursor..cursor + 4] != b"PK\x01\x02" {
            return Err("Malformed resource APK directory".into());
        }
        let length = usize::from(le16(&directory, cursor + 28));
        let next = cursor
            + 46
            + length
            + usize::from(le16(&directory, cursor + 30))
            + usize::from(le16(&directory, cursor + 32));
        if next > directory.len() {
            return Err("Truncated resource APK directory".into());
        }
        if &directory[cursor + 46..cursor + 46 + length] == b"resources.arsc" {
            if found.is_some() {
                return Err("Duplicate resources.arsc in resource APK".into());
            }
            found = Some(directory[cursor..next].to_vec());
        }
        cursor = next;
    }
    if cursor != directory.len() {
        return Err("Unexpected resource APK directory data".into());
    }
    zip_entry(
        &mut file,
        &found.ok_or("Resource APK has no resources.arsc")?,
        directory_offset,
        "resources.arsc",
        8 * 1024 * 1024,
    )
}

#[cfg(test)]
pub fn apk(file: &mut File, size: u64, display: &str) -> Result<String, String> {
    apk_with_config(file, size, display, None)
}

#[cfg(test)]
pub fn apk_with_config(
    file: &mut File,
    size: u64,
    display: &str,
    resource_config_hex: Option<&str>,
) -> Result<String, String> {
    apk_with_options(file, size, display, resource_config_hex, &[], &[], None)
}

fn zip_directory(file: &mut File, size: u64) -> Result<(u16, u32, Vec<u8>), String> {
    if size < 22 {
        return Err("Truncated ZIP end record.".into());
    }
    let tail_size = size.min(65_557) as usize;
    let mut tail = vec![0; tail_size];
    read_at(file, size - tail_size as u64, &mut tail)?;
    let end = (0..=tail_size - 22)
        .rev()
        .find(|&i| {
            &tail[i..i + 4] == b"PK\x05\x06"
                && i + 22 + usize::from(le16(&tail, i + 20)) == tail_size
        })
        .ok_or("ZIP end record not found.")?;
    let count = le16(&tail, end + 10);
    let central_size = le32(&tail, end + 12);
    let central_offset = le32(&tail, end + 16);
    if le16(&tail, end + 4) != 0
        || le16(&tail, end + 6) != 0
        || le16(&tail, end + 8) != count
        || count == u16::MAX
        || central_size == u32::MAX
        || central_offset == u32::MAX
    {
        return Err("Multi-disk and ZIP64 archives are not supported.".into());
    }
    if count > 4096
        || central_size > 1024 * 1024
        || u64::from(central_offset) + u64::from(central_size)
            > size - tail_size as u64 + end as u64
    {
        return Err("ZIP directory exceeds inspection limits or has invalid bounds.".into());
    }
    let mut directory = vec![0; central_size as usize];
    read_at(file, u64::from(central_offset), &mut directory)?;
    Ok((count, central_offset, directory))
}

#[path = "rea_bundle_arrays.rs"]
mod bundle_arrays;

pub(crate) fn bundle_metadata(bytes: &[u8]) -> Result<Value, String> {
    use plist::stream::{Event, Reader};
    let mut events = Reader::new(std::io::Cursor::new(bytes));
    if !matches!(events.next(), Some(Ok(Event::StartDictionary(_)))) {
        return Err("Expected Info.plist dictionary".into());
    }
    let mut fields = json!({});
    let mut usage = Vec::new();
    let mut arrays = bundle_arrays::Declarations::default();
    let mut key = None;
    let mut depth = 1usize;
    let mut seen = std::collections::HashSet::new();
    for (index, event) in events.enumerate() {
        if index >= 8192 || depth > 32 || depth == 0 {
            return Err("Unexpected or excessive Info.plist content".into());
        }
        let event = event.map_err(|e| e.to_string())?;
        arrays.observe(depth, key.as_deref(), &event);
        match event {
            Event::EndCollection => depth -= 1,
            Event::StartDictionary(_) | Event::StartArray(_) => {
                if depth == 1 && key.take().is_none() { return Err("Invalid plist key".into()); }
                depth += 1;
            }
            Event::String(text) if depth == 1 && key.is_none() => {
                if text.len() > 512 || !seen.insert(text.to_string()) {
                    return Err("Duplicate or oversized plist key".into());
                }
                key = Some(text.into_owned());
            }
            value if depth == 1 => {
                let name = key.take().ok_or("Invalid plist key")?;
                if name.starts_with("NS") && name.ends_with("UsageDescription")
                    && name.len() <= 96 && name.bytes().all(|b| b.is_ascii_alphanumeric())
                    && matches!(&value, Event::String(text) if !text.trim().is_empty()) {
                    if usage.len() < 32 { usage.push(name); }
                    else { fields["usage_keys_truncated"] = json!(true); }
                    continue;
                }
                if matches!(name.as_str(), "CFBundleDisplayName" | "CFBundleName" |
                    "CFBundleExecutable" | "CFBundleIdentifier" |
                    "CFBundleShortVersionString" | "CFBundleVersion" | "MinimumOSVersion" | "LSMinimumSystemVersion") {
                    if let Event::String(text) = value {
                        if text.len() > 256 || text.chars().any(char::is_control) {
                            if matches!(name.as_str(), "CFBundleDisplayName" | "CFBundleName") { continue; }
                            return Err("Invalid bundle metadata".into());
                        }
                        fields[name] = json!(text);
                    }
                }
            }
            _ => {}
        }
    }
    if depth != 0 || key.is_some() { return Err("Incomplete Info.plist".into()); }
    arrays.attach(&mut fields);
    usage.sort_unstable();
    fields["usage_keys"] = json!(usage);
    let exe = fields["CFBundleExecutable"].as_str().ok_or("Missing CFBundleExecutable")?;
    if matches!(exe, "" | "." | "..") || exe.contains(['/', '\\']) {
        return Err("Invalid CFBundleExecutable".into());
    }
    Ok(fields)
}

pub(super) fn apk_package(path: &std::path::Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    let (count, offset, directory) = zip_directory(&mut file, size)?;
    let mut rest = directory.as_slice();
    let mut manifest = None;
    for _ in 0..count {
        let header = rest.get(..46).filter(|header| header.starts_with(b"PK\x01\x02"))
            .ok_or("Invalid APK directory entry")?;
        let name_end = 46 + usize::from(le16(header, 28));
        let next = name_end + usize::from(le16(header, 30)) + usize::from(le16(header, 32));
        let (entry, tail) = rest.split_at_checked(next).ok_or("Truncated APK directory entry")?;
        rest = tail;
        if &entry[46..name_end] != b"AndroidManifest.xml" {
            continue;
        }
        if manifest.is_some() {
            return Err("Duplicate APK manifest entries".into());
        }
        let xml = zip_entry(&mut file, entry, offset, "AndroidManifest.xml", 1024 * 1024)?;
        if crc32(&xml) != le32(header, 16) {
            return Err("APK manifest CRC mismatch".into());
        }
        manifest = Some(super::manifest::parse(&xml)?);
    }
    if !rest.is_empty() {
        return Err("Unexpected trailing APK directory entries".into());
    }
    let manifest = manifest.ok_or("Missing APK manifest")?;
    let root = manifest["elements"].get(0).filter(|element| element["element"] == "manifest")
        .ok_or("Missing APK manifest root")?;
    root["attributes"]["package"].as_str().map(str::to_owned).ok_or_else(|| "Missing APK package name".into())
}

pub(crate) fn check_overlay(path: &std::path::Path, package: &str, target: &str, expected: &str) -> Result<Vec<u8>, &'static str> {
    let mut file = File::open(path).map_err(|_| "overlay_unavailable")?;
    let size = file.metadata().map_err(|_| "overlay_unavailable")?.len();
    let (count, offset, directory) = zip_directory(&mut file, size).map_err(|_| "overlay_invalid_zip")?;
    let mut rest = directory.as_slice();
    let mut manifest = None;
    let mut table = None;
    let invalid = "overlay_invalid_zip";
    for _ in 0..count {
        let header = rest.get(..46).ok_or(invalid)?;
        if !header.starts_with(b"PK\x01\x02") {
            return Err(invalid);
        }
        let end = 46 + usize::from(le16(header, 28));
        let next = end + usize::from(le16(header, 30)) + usize::from(le16(header, 32));
        let name = rest.get(46..end).ok_or(invalid)?;
        rest = rest.get(next..).ok_or(invalid)?;
        let (slot, limit) = match name {
            b"AndroidManifest.xml" => (&mut manifest, 1024 * 1024),
            b"resources.arsc" => (&mut table, 8 * 1024 * 1024),
            _ => continue,
        };
        if slot.is_some() {
            return Err(invalid);
        }
        let bytes = zip_entry(&mut file, header, offset, std::str::from_utf8(name).map_err(|_| invalid)?, limit)
            .map_err(|_| "overlay_entry_unavailable")?;
        if crc32(&bytes) != le32(header, 16) {
            return Err("overlay_zip_crc_mismatch");
        }
        *slot = Some((le32(header, 16), bytes));
    }
    if !rest.is_empty() {
        return Err(invalid);
    }
    let (xml_crc, xml) = manifest.ok_or("overlay_missing_manifest")?;
    let (table_crc, resources) = table.ok_or("overlay_missing_table")?;
    if format!("0x{:08x}", xml_crc ^ table_crc) != expected {
        return Err("overlay_crc_mismatch");
    }
    let parsed = super::manifest::parse(&xml).map_err(|_| "overlay_invalid_manifest")?;
    let elements = parsed["elements"].as_array().ok_or("overlay_invalid_manifest")?;
    if parsed["truncated"] == true || elements.iter().filter(|e| e["element"] == "manifest").count() != 1
        || elements[0]["element"] != "manifest" || elements[0]["attributes"]["package"] != package {
        return Err("overlay_package_mismatch");
    }
    let mut overlays = elements.iter().filter(|e| e["element"] == "overlay");
    if overlays.next().is_none_or(|e| e["attributes"]["targetPackage"] != target) || overlays.next().is_some() {
        return Err("overlay_target_mismatch");
    }
    Ok(resources)
}

#[path = "rea_ipa_dependencies.rs"]
mod ipa_dependencies;

pub fn ipa(file: &mut File, size: u64, display: &str) -> Result<String, String> {
    ipa_report(file, size, display, None)
}

pub(crate) fn ipa_component(path: &std::path::Path, display: &str, token: &str) -> Result<String, String> {
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ipa"))
        || token.len() != 16 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected an IPA and a valid component ID".into());
    }
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() { return Err("Expected a regular IPA file".into()); }
    ipa_report(&mut file, metadata.len(), display, Some(token))
}

fn ipa_report(file: &mut File, size: u64, display: &str, selected: Option<&str>) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let (count, offset, directory) = zip_directory(file, size)?;
    let mut remaining = directory.as_slice();
    let mut files = std::collections::BTreeMap::new();
    let mut names = std::collections::HashSet::new();
    let mut bundles = std::collections::BTreeSet::new();
    let mut extensions = std::collections::BTreeSet::new();
    let mut inventory = ipa_dependencies::Inventory::default();
    for _ in 0..count {
        let header = remaining.get(..46).ok_or("Truncated IPA directory")?;
        if !header.starts_with(b"PK\x01\x02") {
            return Err("Malformed IPA directory".into());
        }
        let end = 46 + usize::from(le16(header, 28));
        let next = end + usize::from(le16(header, 30)) + usize::from(le16(header, 32));
        let raw = remaining.get(46..end).ok_or("Truncated IPA name")?;
        remaining = remaining.get(next..).ok_or("Truncated IPA entry")?;
        let name = std::str::from_utf8(raw).map_err(|_| "Invalid IPA filename")?;
        let mut parts = name.split('/');
        let (Some("Payload"), Some(app)) = (parts.next(), parts.next()) else { continue };
        if !app.ends_with(".app") || app == ".app" { continue; }
        inventory.record(name);
        let (leaf, extension) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(leaf), None, None, None) => (leaf, false),
            (Some("PlugIns"), Some(plugin), Some(leaf), None)
                if plugin.ends_with(".appex") && plugin != ".appex" => (leaf, true),
            _ => continue,
        };
        if leaf.is_empty() { continue; }
        if name.len() > 512 || name.contains('\\') || name.chars().any(char::is_control)
            || matches!(leaf, "." | "..") || !names.insert(name) {
            return Err("Invalid or duplicate IPA bundle entry".into());
        }
        bundles.insert(app);
        if extension {
            let folder = &name["Payload/".len()..name.len() - leaf.len() - 1];
            extensions.insert(folder);
        }
        files.insert(name, header);
    }
    if !remaining.is_empty() { return Err("Unexpected trailing IPA directory data".into()); }
    let mut metadata = json!({});
    let mut declared = std::collections::HashSet::new();
    let fingerprint = Sha256::digest(&directory);
    let mut components = Vec::new();
    let mut selected_folder = None;
    for &bundle in bundles.iter().chain(&extensions).take(16) {
        let path = format!("Payload/{bundle}/Info.plist");
        let Some(header) = files.get(path.as_str()) else {
            if bundle.ends_with(".appex") { metadata[bundle] = json!({"error":"Missing Info.plist"}); }
            continue;
        };
        let info = zip_entry(file, header, offset, &path, 256 * 1024)
            .and_then(|bytes| bundle_metadata(&bytes));
        metadata[bundle] = match info {
            Ok(mut fields) => {
                let exe = fields["CFBundleExecutable"].as_str().unwrap().to_owned();
                let target = format!("Payload/{bundle}/{exe}");
                fields["present"] = json!(files.contains_key(target.as_str()));
                if let Some((app, _)) = bundle.split_once("/PlugIns/") {
                    fields["parent_app"] = json!(app);
                }
                let digest = Sha256::new().chain_update(fingerprint).chain_update(target.as_bytes()).finalize();
                let id = format!("{digest:x}")[..16].to_owned();
                if fields["present"] == true {
                    if selected == Some(id.as_str()) && selected_folder.replace(bundle).is_some() {
                        return Err("Ambiguous IPA component".into());
                    }
                    components.push(json!({"id":id,"folder":bundle,"executable":exe}));
                }
                declared.insert(target);
                fields
            }
            Err(error) => json!({"error":error}),
        };
    }
    if selected.is_some() && selected_folder.is_none() {
        return Err("IPA component unavailable or changed. Inspect the IPA again.".into());
    }
    let mut candidates = Vec::new();
    for (name, header) in files {
        let (parent, leaf) = name.rsplit_once('/').unwrap();
        if let Some(folder) = selected_folder {
            if parent.strip_prefix("Payload/") != Some(folder) || !declared.contains(name) { continue; }
        }
        let extension = parent.ends_with(".appex");
        let priority = if declared.contains(name) && !extension { 0 }
            else if declared.contains(name) { 1 }
            else if parent.rsplit('/').next().unwrap().strip_suffix(".app") == Some(leaf) { 2 }
            else if !extension && !leaf.contains('.') { 3 }
            else { continue };
        candidates.push((name, header, priority));
    }
    candidates.sort_by_key(|item| item.2);
    let mut results = Vec::new();
    let mut budget = ArchiveBudget::new();
    for &(name, header, _) in candidates.iter().take(8) {
        let result = budget.open(file, header, offset, name).and_then(|(mut reader, size)| {
            let mut magic = [0u8; 4];
            read_at(&mut reader, 0, &mut magic)?;
            let report = if super::macho::matches(&magic) {
                super::macho::inspect(&mut reader, size, name)?
            } else if super::macho::matches_universal(&magic) {
                super::macho::inspect_universal(&mut reader, size, name)?
            } else {
                return Err("No Mach-O signature".into());
            };
            serde_json::from_str::<Value>(&report).map_err(|e| e.to_string())
        });
        results.push(match result {
            Ok(mut report) => {
                if declared.contains(name) { inventory.annotate(name, &mut report); }
                let mut item = json!({"path":name});
                item["binary"] = report;
                item
            }
            Err(error) => json!({"path": name, "error": error}),
        });
    }
    if let Some(folder) = selected_folder {
        let fields = metadata[folder].take();
        return Ok(json!({"format":"IPA","path":display,"selected_component":folder,
            "metadata":{(folder):fields},"candidates":results,
            "scope":"Selected declared executable only. Static metadata, signature unverified."}).to_string());
    }
    Ok(json!({"format":"IPA", "components":components, "metadata":metadata, "path":display, "entries":count,
        "bundles":bundles.iter().take(16).collect::<Vec<_>>(),
        "extensions":extensions.iter().take(16).collect::<Vec<_>>(),"extension_count":extensions.len(),
        "truncated":candidates.len()>8 || bundles.len()+extensions.len()>16, "candidates":results,
        "scope":"Declared executables first, then filename candidates. Signatures are not verified. Streamed sequentially to temporary storage, up to 128 MiB per file and 256 MiB total."
    }).to_string())
}

pub fn apk_with_options(
    file: &mut File,
    size: u64,
    display: &str,
    resource_config_hex: Option<&str>,
    resource_apks: &[std::path::PathBuf],
    resource_package_map: &[super::resources::PackageRemap],
    method: Option<(super::DexQuery<'_>, Option<&str>)>,
) -> Result<String, String> {
    let (count, central_offset, directory) = zip_directory(file, size)?;
    let mut cursor = 0usize;
    let mut entries = Vec::new();
    let mut dex_count = 0usize;
    let mut manifest = false;
    let mut manifest_details = Value::Null;
    let mut manifest_crc = None;
    let mut table_crc = None;
    let mut resources_entry: Option<Vec<u8>> = None;
    let mut dex_entries = Vec::new();
    let mut dex_names = std::collections::HashSet::new();
    let mut native_count = 0usize;
    let mut native_entries = Vec::new();
    let mut native_names = std::collections::HashSet::new();
    for _ in 0..count {
        if cursor + 46 > directory.len() || &directory[cursor..cursor + 4] != b"PK\x01\x02" {
            return Err("Malformed ZIP central directory.".into());
        }
        let name_len = usize::from(le16(&directory, cursor + 28));
        let extra = usize::from(le16(&directory, cursor + 30));
        let comment = usize::from(le16(&directory, cursor + 32));
        let next = cursor + 46 + name_len + extra + comment;
        if next > directory.len() {
            return Err("Truncated ZIP central directory entry.".into());
        }
        let name = String::from_utf8_lossy(&directory[cursor + 46..cursor + 46 + name_len]);
        if method.is_some_and(|(_, target)| target.is_some_and(|t| t != name) || !name.starts_with("classes")) {
            cursor = next;
            continue;
        }
        if name == "AndroidManifest.xml" && method.is_none() {
            if manifest {
                return Err("Duplicate AndroidManifest.xml entries".into());
            }
            manifest = true;
            manifest_details = match zip_entry(
                file,
                &directory[cursor..next],
                central_offset,
                &name,
                1024 * 1024,
            )
            .and_then(|bytes| {
                manifest_crc = Some((le32(&directory, cursor + 16), crc32(&bytes)));
                super::manifest::parse(&bytes)
            })
            {
                Ok(value) => value,
                Err(error) => json!({"error":error}),
            };
        }
        let dex_suffix = name
            .strip_prefix("classes")
            .and_then(|n| n.strip_suffix(".dex"));
        if dex_suffix.is_some_and(|n| {
            n.is_empty()
                || (n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0') && n != "1")
        }) {
            if name.len() > 64 || !dex_names.insert(name.to_string()) {
                return Err("Duplicate or oversized APK DEX entry name".into());
            }
            dex_count += 1;
            if dex_entries.len() < 4 || method.is_some() {
                dex_entries.push((name.to_string(), directory[cursor..cursor + 46].to_vec()));
            }
        }
        if name.starts_with("lib/") && name.ends_with(".so") {
            let mut parts = name.split('/');
            let valid = parts.next() == Some("lib")
                && parts.next().is_some_and(|abi| !abi.is_empty())
                && parts.next().is_some_and(|file| file.len() > 3)
                && parts.next().is_none();
            if valid {
                if !native_names.insert(name.to_string()) { return Err("Duplicate native library entry in APK".into()); }
                native_count += 1;
                if native_entries.len() < 4 { native_entries.push((name.to_string(), directory[cursor..next].to_vec())); }
            }
        }
        if name == "resources.arsc" {
            if resources_entry.is_some() {
                return Err("Duplicate resources.arsc entries".into());
            }
            resources_entry = Some(directory[cursor..next].to_vec());
        }
        if entries.len() < 40 {
            entries.push(json!({"name":name.chars().take(256).collect::<String>(),"compressed_bytes":le32(&directory,cursor+20),"uncompressed_bytes":le32(&directory,cursor+24),"method":le16(&directory,cursor+10)}));
        }
        cursor = next;
    }
    if cursor != directory.len() {
        return Err("Unexpected data in ZIP central directory.".into());
    }
    let batch = match method {
        Some((super::DexQuery::Search(query, 0), None)) => Some((query, 0)),
        Some((super::DexQuery::Batch(query, first), None)) => {
            let start = dex_entries.iter().position(|(name, _)| name == first)
                .ok_or("Starting DEX entry no longer exists in APK")?;
            Some((query, start))
        }
        _ => None,
    };
    if let Some((query, start)) = batch {
        let mut budget = ArchiveBudget::new();
        let mut pages = Vec::new();
        let mut pending = Vec::new();
        let mut pending_count = 0usize;
        let mut matches = 0usize;
        for (name, entry) in dex_entries.into_iter().skip(start) {
            if pages.len() >= 16 || matches >= 20 {
                pending_count += 1;
                if pending.len() < 16 { pending.push(name); }
                continue;
            }
            let page = (|| -> Result<Value, String> {
                if le32(&entry, 24) > 16 * 1024 * 1024 {
                    return Err("DEX exceeds the 16 MiB code inspection limit".into());
                }
                let (mut reader, size) = budget.open(file, &entry, central_offset, &name)?;
                dex_value(&mut reader, size, &name, false, Some(super::DexQuery::Search(query, 0)))
            })();
            match page {
                Ok(result) => {
                    matches += result["search"]["matches"].as_array().map_or(0, Vec::len);
                    pages.push(result);
                }
                Err(error) => pages.push(json!({"dex":name,"error":error})),
            }
        }
        let failed = pages.iter().filter(|p| p["error"].is_string()).count();
        let paged = pages.iter().filter(|p| p["search"]["next_dex_start"].is_number()).count();
        let scanned: u64 = pages.iter().filter_map(|p| p["search"]["scanned"].as_u64()).sum();
        let mut result = json!({"path":display,"dex_method_query":query,"dex_count":dex_count,
            "pending_entries":pending,"pending_count":pending_count,"match_count":matches,"scanned_methods":scanned,
            "failed_entries":failed,"entries_with_more_pages":paged,
            "search_complete":failed == 0 && paged == 0 && pending.is_empty() && pages.len() == dex_count});
        result["previous_entries"] = json!(start);
        if pending.len() > 1 {
            result["next_batch_from"] = json!(pending[0]);
        }
        result["pages"] = Value::Array(pages);
        return Ok(result.to_string());
    }
    if manifest_details.get("elements").is_some() {
        let tables_result = (|| -> Result<Vec<Vec<u8>>, String> {
            let mut tables = Vec::new();
            if let Some(entry) = resources_entry {
                let bytes = zip_entry(
                    file,
                    &entry,
                    central_offset,
                    "resources.arsc",
                    8 * 1024 * 1024,
                )?;
                table_crc = Some((le32(&entry, 16), crc32(&bytes)));
                tables.push(bytes);
            }
            for path in resource_apks {
                tables.push(resource_archive(path)?);
            }
            Ok(tables)
        })();
        match tables_result {
            Ok(tables) if !tables.is_empty() => {
                let refs: Vec<&[u8]> = tables.iter().map(Vec::as_slice).collect();
                if let Err(error) = super::resources::resolve_tables_mapped(
                    &refs,
                    &mut manifest_details,
                    resource_config_hex,
                    resource_package_map,
                ) {
                    manifest_details["resource_resolution"] = json!({"error":error});
                }
            }
            Ok(_) if !resource_package_map.is_empty() => {
                manifest_details["resource_resolution"] =
                    json!({"error":"Dynamic package mappings require resource tables"})
            }
            Ok(_) => {
                manifest_details["resource_resolution"] =
                    json!({"unresolved":"No resources.arsc provided"})
            }
            Err(error) => manifest_details["resource_resolution"] = json!({"error":error}),
        }
    }
    if let (Some((man, actual_man)), Some((arsc, actual_arsc))) = (manifest_crc, table_crc) {
        manifest_details["idmap_crc"] = json!({
            "declared": format!("0x{:08x}", man ^ arsc),
            "computed": format!("0x{:08x}", actual_man ^ actual_arsc),
            "manifest_matches": man == actual_man,
            "table_matches": arsc == actual_arsc,
        });
    }
    let mut budget = ArchiveBudget::new();
    if let Some((index, Some(target))) = method {
        let (name, entry) = dex_entries.first().ok_or("DEX entry not found in APK")?;
        if name != target { return Err("Unexpected DEX entry".into()); }
        let (mut reader, size) = budget.open(file, entry, central_offset, name)?;
        let mut report = dex_value(&mut reader, size, name, false, Some(index))?;
        report["path"] = json!(display);
        return Ok(report.to_string());
    }
    let mut dex_results = Vec::new();
    for (name, entry) in dex_entries {
        let result =
            budget.open(file, &entry, central_offset, &name).and_then(|(mut cursor, size)| {
                dex_value(&mut cursor, size, &name, false, None)
            });
        dex_results.push(match result {
            Ok(value) => {
                let mut item = json!({"name":name});
                item["analysis"] = value;
                item
            }
            Err(error) => json!({"name":name,"error":error}),
        });
    }
    let mut reports = Vec::new();
    let names: Vec<_> = dex_results.iter().map(|entry| entry["name"].as_str().unwrap_or("").to_owned()).collect();
    for (entry, name) in dex_results.iter_mut().zip(&names) {
        if let Some(code) = entry.get_mut("analysis").and_then(|analysis| analysis.get_mut("code")) {
            reports.push((name.as_str(), code));
        }
    }
    super::dex_links::link(reports);
    let mut native_results = Vec::new();
    for (name, entry) in native_entries {
        let result = budget.open(file, &entry, central_offset, &name).and_then(|(mut cursor, size)| {
            let mut data = [0u8; 20];
            if size < 20 || cursor.read_exact(&mut data).is_err() || !data.starts_with(b"\x7fELF") {
                return Err("Native library is not an ELF file".into());
            }
            let machine = match data[5] {
                1 => u16::from_le_bytes([data[18], data[19]]),
                2 => u16::from_be_bytes([data[18], data[19]]),
                _ => return Err("Unsupported ELF byte order".into()),
            };
            let mut analysis = super::elf::inspect(&mut cursor, size)?;
            analysis["machine"] = json!(match machine { 3=>"x86",62=>"x86_64",40=>"ARM",183=>"ARM64",243=>"RISC-V",_=>"unknown" });
            Ok(analysis)
        });
        native_results.push(match result {
            Ok(value) => {
                let mut item = json!({"name":name});
                item["analysis"] = value;
                item
            }
            Err(error) => json!({"name":name,"error":error}),
        });
    }
    let mut report = json!({"path":display,"format":"APK (ZIP directory)","entry_count":count,"manifest_present":manifest,"dex_entry_count":dex_count,"dex_truncated":dex_count > 4,"native_library_count":native_count,"native_libraries_truncated":native_count>4,"truncated":count > 40,"limitations":"At most four DEX files and four native libraries are streamed sequentially to temporary storage (128 MiB each, 256 MiB combined). Signatures and CRCs are not verified; resource, DEX and native analysis are partial."});
    report["manifest"] = manifest_details;
    report["dex"] = Value::Array(dex_results);
    report["native_libraries"] = Value::Array(native_results);
    report["entries"] = Value::Array(entries);
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

fn crc_comparison(expected: u32, computed: u32) -> Value {
    let status = if expected == computed { "match" } else { "mismatch" };
    json!({"expected":format!("{expected:08x}"),"computed":format!("{computed:08x}"),"status":status})
}

pub fn uimage(file: &mut File, size: u64, display: &str) -> Result<String, String> {
    if size < 64 {
        return Err("Truncated U-Boot uImage header.".into());
    }
    let mut header = [0u8; 64];
    read_at(file, 0, &mut header)?;
    let payload = be32(&header, 12);
    if u64::from(payload) + 64 > size {
        return Err("uImage payload extends beyond the file.".into());
    }
    let name_end = header[32..64].iter().position(|&b| b == 0).unwrap_or(32);
    let expected_header = be32(&header, 4);
    header[4..8].fill(0);
    let mut crc = flate2::Crc::new();
    crc.update(&header);
    let header_crc = crc_comparison(expected_header, crc.sum());
    let expected_data = be32(&header, 24);
    let payload_crc = if payload <= 128 * 1024 * 1024 {
        let mut crc = flate2::Crc::new();
        let mut remaining = payload as usize;
        let mut buffer = vec![0; remaining.min(64 * 1024)];
        while remaining != 0 {
            let n = remaining.min(buffer.len());
            file.read_exact(&mut buffer[..n]).map_err(|e| e.to_string())?;
            crc.update(&buffer[..n]);
            remaining -= n;
        }
        crc_comparison(expected_data, crc.sum())
    } else {
        json!({"expected":format!("{expected_data:08x}"),"status":"skipped_size_limit"})
    };
    serde_json::to_string_pretty(&json!({
        "path":display,"format":"U-Boot legacy uImage",
        "name":String::from_utf8_lossy(&header[32..32+name_end]),
        "payload_size_bytes":payload,"trailing_bytes":size - 64 - u64::from(payload),
        "header_crc32":header_crc,"payload_crc32":payload_crc,
        "load_address":be32(&header,16),"entry_address":be32(&header,20),
        "os_id":header[28],"architecture_id":header[29],"type_id":header[30],"compression_id":header[31],
        "limitations":"CRC32 checks cover the header and up to 128 MiB of declared payload. Larger payloads are skipped. No signature validation or extraction."
    })).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn chat_method_selection_displays_all_array_variants_as_pseudocode() {
        let project = tempfile::tempdir().unwrap();
        let apk = project.path().join("Array Notes.apk");
        for opcode in 0x44u16..=0x51 {
            let mut dex = sample_dex();
            dex.resize(194, 0);
            dex[32..36].copy_from_slice(&194u32.to_le_bytes());
            dex[172..174].copy_from_slice(&4u16.to_le_bytes());
            dex[184..188].copy_from_slice(&3u32.to_le_bytes());
            dex[188..190].copy_from_slice(&opcode.to_le_bytes());
            dex[190..192].copy_from_slice(&0x0302u16.to_le_bytes());
            dex[192..194].copy_from_slice(&0x000eu16.to_le_bytes());
            std::fs::write(&apk, sample_zip(&[("classes.dex",dex.clone())])).unwrap();
            std::fs::write(project.path().join("arrays.dex"),dex).unwrap();
            for request in [r#"@rea "/workspace/Array Notes.apk" /method test"#, "@rea /workspace/arrays.dex /method test"] {
                let search = crate::actions::rea_initial_action(request).unwrap();
                let (ok, report) = crate::flow::run_step(project.path(), &search);
                assert!(ok, "{report}");
                let choices = crate::actions::method_choices("inspect_binary", &report);
                let selected = crate::actions::rea_initial_action(&choices[0].command).unwrap();
                let (ok, result) = crate::flow::run_step(project.path(), &selected);
                assert!(ok, "{result}");
                let card = crate::rea::method_view::preview("inspect_binary", &result).unwrap();
                assert_eq!(card.kind, crate::rea::method_view::PreviewKind::Pseudo);
                assert!(!card.partial, "opcode {opcode:x}");
                assert!(card.text.contains("v2") && card.text.contains("v3"));
                assert!(card.text.ends_with("return;"));
                let stored = crate::actions::format_result("inspect_binary", &result);
                let (name, content) = crate::flow::stored_result(&stored).unwrap();
                assert_eq!(crate::rea::method_view::preview(&name, &content).unwrap().text, card.text);
            }
        }
    }

    #[test]
    fn dex_payloads_survive_apk_method_selection_and_shared_chat_cards() {
        let project = tempfile::tempdir().unwrap();
        for (opcode, case_count) in [(0x002bu16,1u16),(0x002c,1),(0x002b,129),(0x0026,1)] {
            let mut words = if opcode == 0x26 {
                vec![opcode,4,0,0x000e,0x0300,1,3,0,0x0201,3]
            } else if opcode == 0x2b {
                vec![opcode,6,0,0x1012,0x000f,0x000f,0x0100,case_count,7,0,5,0]
            } else {vec![opcode,6,0,0x1012,0x000f,0x000f,0x0200,1,7,0,5,0]};
            for _ in 1..case_count { words.extend([5,0]); }
            let mut dex = sample_dex();
            dex.truncate(188);
            dex[32..36].copy_from_slice(&((188 + words.len()*2) as u32).to_le_bytes());
            dex[184..188].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {dex.extend_from_slice(&word.to_le_bytes());}
            std::fs::write(project.path().join("Switch Notes.apk"),sample_zip(&[("classes.dex",dex)])).unwrap();
            let search = crate::actions::rea_initial_action(r#"@rea "/workspace/Switch Notes.apk" /method test"#).unwrap();
            let (ok,output) = crate::flow::run_step(project.path(),&search);
            assert!(ok,"{output}");
            let choices = crate::actions::method_choices("inspect_binary",&output);
            let select = crate::actions::rea_initial_action(&choices[0].command).unwrap();
            let (ok,output) = crate::flow::run_step(project.path(),&select);
            assert!(ok,"{output}");
            let stored = crate::actions::format_result("inspect_binary",&output);
            let (name,content) = crate::flow::stored_result(&stored).unwrap();
            let card = crate::rea::method_view::preview(&name,&content).unwrap();
            if opcode == 0x26 {
                assert_eq!(card.kind,crate::rea::method_view::PreviewKind::Pseudo);
                assert!(!card.partial);
                assert_eq!(card.references.as_deref(),Some("payload@4 · 3 × 1 B · 0x01 0x02 0x03"));
            } else if case_count > 128 {
                assert_eq!(card.kind,crate::rea::method_view::PreviewKind::Instructions);
                assert!(card.partial);
                assert!(card.text.contains("default → 0003"));
                assert!(card.text.contains("… (+113)"));
            } else {
                assert_eq!(card.kind,crate::rea::method_view::PreviewKind::Pseudo);
                assert!(!card.partial,"{content}");
                assert!(card.text.contains("case 7: goto L5; default: goto L3;"));
                assert!(card.text.contains("L5:"));
            }
        }
    }

    #[test]
    fn long_arithmetic_survives_apk_selection_and_stored_chat_results() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("Long Notes.apk");
        for opcode in (0x9bu16..=0xa5).chain(0xbb..=0xc5) {
            let two_address = opcode >= 0xbb;
            let words = if two_address { vec![opcode | 0x2000, 0x0010] }
                else { vec![opcode, 0x0402, 0x0010] };
            let mut dex = sample_dex();
            dex.truncate(188);
            dex[32..36].copy_from_slice(&((188 + words.len()*2) as u32).to_le_bytes());
            dex[172..174].copy_from_slice(&6u16.to_le_bytes());
            dex[184..188].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words { dex.extend(word.to_le_bytes()); }
            std::fs::write(&file, sample_zip(&[("classes.dex", dex)])).unwrap();
            let search = crate::actions::rea_initial_action(r#"@rea "/workspace/Long Notes.apk" /method test"#).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &search);
            assert!(ok, "{output}");
            let choices = crate::actions::method_choices("inspect_binary", &output);
            let action = crate::actions::rea_initial_action(&choices[0].command).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            let block = crate::actions::format_result("inspect_binary", &output);
            let (name, content) = crate::flow::stored_result(&block).unwrap();
            let card = crate::rea::method_view::preview(&name, &content).unwrap();
            assert_eq!(card.kind, crate::rea::method_view::PreviewKind::Pseudo);
            assert!(!card.partial, "opcode {opcode:x}");
            assert!(card.text.starts_with("wide(v0, v1) = "));
            assert!(card.text.ends_with("return wide(v0, v1);"));
        }
    }

    #[test]
    fn floating_arithmetic_preserves_pseudocode_through_apk_chat_reports() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("Float Notes.apk");
        for opcode in (0xa6u16..=0xaf).chain(0xc6..=0xcf) {
            let two = opcode >= 0xc6;
            let double = if two { opcode >= 0xcb } else { opcode >= 0xab };
            let ret = if double {0x0010} else {0x000f};
            let words = if two { vec![opcode | 0x2000,ret] } else { vec![opcode,0x0402,ret] };
            let mut dex = sample_dex();
            dex.truncate(188);
            dex[32..36].copy_from_slice(&((188 + words.len()*2) as u32).to_le_bytes());
            dex[172..174].copy_from_slice(&6u16.to_le_bytes());
            dex[184..188].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words { dex.extend(word.to_le_bytes()); }
            std::fs::write(&file,sample_zip(&[("classes.dex",dex)])).unwrap();
            let action = crate::actions::rea_initial_action(r#"@rea "/workspace/Float Notes.apk" /dex 0 classes.dex"#).unwrap();
            let (ok,output) = crate::flow::run_step(project.path(),&action);
            assert!(ok,"{output}");
            let stored = crate::actions::format_result("inspect_binary",&output);
            let (name,content) = crate::flow::stored_result(&stored).unwrap();
            let card = crate::rea::method_view::preview(&name,&content).unwrap();
            assert_eq!(card.kind,crate::rea::method_view::PreviewKind::Pseudo);
            assert!(!card.partial,"opcode {opcode:x}");
            assert!(card.text.contains(if double {"f64::from_bits"} else {"f32::from_bits"}));
            assert!(card.text.contains(".to_bits();"));
        }
    }

    #[test]
    fn selecting_a_long_apk_method_expands_the_overview_budget() {
        let project = tempfile::tempdir().unwrap();
        let mut dex = sample_dex();
        dex.resize(388,0);
        dex[32..36].copy_from_slice(&388u32.to_le_bytes());
        dex[184..188].copy_from_slice(&100u32.to_le_bytes());
        dex[188..].fill(0);
        dex[386..388].copy_from_slice(&0x000eu16.to_le_bytes());
        std::fs::write(project.path().join("Long Method.apk"),sample_zip(&[("classes.dex",dex)])).unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            let (ok,output) = crate::flow::run_step(project.path(),&action);
            assert!(ok,"{output}");
            output
        };
        let overview = run(r#"@rea "/workspace/Long Method.apk""#);
        let report: Value = serde_json::from_str(&overview).unwrap();
        let body = &report["dex"][0]["analysis"]["code"]["methods"][0]["code"];
        assert_eq!(body["stop_reason"],"instruction_limit");
        assert_eq!(body["decoded_code_units"],64);
        let choices = crate::actions::method_choices("inspect_binary",&overview);
        let method = choices.iter().find(|item| item.kind == "method").unwrap();
        let output = run(&method.command);
        let report: Value = serde_json::from_str(&output).unwrap();
        let body = &report["code"]["methods"][0]["code"];
        assert_eq!(body["decoded_code_units"],100);
        assert_eq!(body["stop_reason"],"end");
        assert_eq!(body["complete"],true);
        let card = crate::rea::method_view::preview("inspect_binary",&output).unwrap();
        assert!(!card.partial && card.text.ends_with("return;"));
        assert_eq!(card.text.lines().count(),100);
    }

    #[test]
    fn damaged_method_is_reported_without_discarding_dex_metadata() {
        let project = tempfile::tempdir().unwrap();
        let mut dex = sample_dex();
        dex[174..176].copy_from_slice(&2u16.to_le_bytes());
        std::fs::write(project.path().join("damaged.dex"),dex).unwrap();
        let run = |request: &str| {
            let action = crate::actions::rea_initial_action(request).unwrap();
            crate::flow::run_step(project.path(),&action)
        };
        let (ok, output) = run("@rea /workspace/damaged.dex");
        assert!(ok,"{output}");
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["format"],"Android DEX");
        let code = &report["code"];
        assert_eq!(code["reference_scan_complete"],false);
        assert!(code["methods"][0]["code"]["error"].as_str().unwrap().contains("incoming"));
        let (ok, error) = run("@rea /workspace/damaged.dex /dex 0");
        assert!(!ok && error.contains("incoming"));
    }

    #[test]
    fn filled_array_results_survive_apk_method_navigation() {
        let project = tempfile::tempdir().unwrap();
        for words in [
            vec![0x2024u16,0,0x0010,0x000c,0x0011],
            vec![0x0225u16,0,0,0x000c,0x0011],
        ] {
            let mut dex = sample_dex();
            dex.truncate(188);
            dex[32..36].copy_from_slice(&((188 + words.len()*2) as u32).to_le_bytes());
            dex[172..174].copy_from_slice(&2u16.to_le_bytes());
            dex[184..188].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {dex.extend(word.to_le_bytes());}
            std::fs::write(project.path().join("Arrays.apk"),sample_zip(&[("classes.dex",dex)])).unwrap();
            let action = crate::actions::rea_initial_action("@rea /workspace/Arrays.apk /method test").unwrap();
            let (ok,search) = crate::flow::run_step(project.path(),&action);
            assert!(ok,"{search}");
            let choices = crate::actions::method_choices("inspect_binary",&search);
            let action = crate::actions::rea_initial_action(&choices[0].command).unwrap();
            let (ok,result) = crate::flow::run_step(project.path(),&action);
            assert!(ok,"{result}");
            let block = crate::actions::format_result("inspect_binary",&result);
            let (name,content) = crate::flow::stored_result(&block).unwrap();
            let card = crate::rea::method_view::preview(&name,&content).unwrap();
            assert!(!card.partial);
            assert_eq!(card.text,"result = dex::filled_new_array(type@0, [v0, v1]);\nv0 = result;\nreturn v0;");
        }
    }

    fn sample_dex() -> Vec<u8> {
        let mut bytes = vec![0u8; 192];
        bytes[..8].copy_from_slice(b"dex\n035\0");
        for (offset, value) in [
            (32, 192u32),
            (36, 112),
            (40, 0x12345678),
            (56, 1),
            (60, 112),
            (88, 1),
            (92, 116),
            (96, 1),
            (100, 124),
            (112, 164),
            (148, 156),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[156..164].copy_from_slice(&[0, 0, 1, 0, 0, 1, 0xac, 1]);
        bytes[164..170].copy_from_slice(b"\x04test\0");
        bytes[172..174].copy_from_slice(&1u16.to_le_bytes());
        bytes[184..188].copy_from_slice(&2u32.to_le_bytes());
        bytes[188..190].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[190..192].copy_from_slice(&0x000fu16.to_le_bytes());
        bytes
    }

    #[test]
    fn chat_batches_cover_all_dex_entries_once_and_reject_stale_names() {
        use crate::actions::{method_choices, rea_command_target, rea_initial_action};
        let names: Vec<_> = std::iter::once("classes.dex".to_owned())
            .chain((2..=35).map(|i| format!("classes{i}.dex"))).collect();
        let entries: Vec<_> = names.iter().map(|name| (name.as_str(), sample_dex())).collect();
        let project = tempfile::tempdir().unwrap();
        let apk = project.path().join("My Notes.apk");
        std::fs::write(&apk, sample_zip(&entries)).unwrap();
        let target = r#"@rea "/workspace/My Notes.apk""#;
        let mut request = format!("{target} /method test");
        let mut visited = Vec::new();
        for pending in [19, 3, 0] {
            let action = rea_initial_action(&request).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            let report: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(report["previous_entries"], visited.len());
            assert_eq!(report["pending_count"], pending);
            assert!(report["pending_entries"].as_array().unwrap().len() <= 16);
            for page in report["pages"].as_array().unwrap() {
                visited.push(page["dex"].as_str().unwrap().to_owned());
            }
            let choices = method_choices("inspect_binary", &output);
            let next = choices.iter().find(|item| item.kind == "dex_batch");
            if pending == 0 {
                assert!(next.is_none());
            } else {
                request = next.unwrap().command.clone();
                assert_eq!(rea_command_target(&request), Some(target));
                assert!(request.ends_with(&format!("/batch {} ", names[visited.len()])));
            }
        }
        assert_eq!(visited, names);
        std::fs::write(apk, sample_zip(&entries[..1])).unwrap();
        let stale = rea_initial_action(&request).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &stale);
        assert!(!ok && output.contains("no longer exists"), "{output}");
    }

    #[test]
    fn chat_search_reports_bad_and_pending_dex_entries() {
        let names: Vec<_> = (2..=17).map(|i| format!("classes{i}.dex")).collect();
        let mut entries = vec![("classes.dex", b"bad".to_vec())];
        entries.extend(names.iter().map(|name| (name.as_str(), sample_dex())));
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("my notes.apk"), sample_zip(&entries)).unwrap();
        let action = crate::actions::rea_initial_action(r#"@rea "/workspace/my notes.apk" /método test"#).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok, "{output}");
        let report: Value = serde_json::from_str(&output).unwrap();
        assert!(report["pages"][0]["error"].is_string());
        assert_eq!(report["match_count"], 15);
        assert_eq!(report["search_complete"], false);
        assert_eq!(report["failed_entries"], 1);
        assert_eq!(report["scanned_methods"], 15);
        let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
        assert!(card.partial && card.text.contains("classes.dex") && card.text.contains("classes17.dex"));
        let choices = crate::actions::method_choices("inspect_binary", &output);
        assert_eq!(choices.len(), 16);
        assert_eq!(choices[15].kind, "pending");
        let pending = crate::actions::rea_initial_action(&choices[15].command).unwrap();
        let (ok, page) = crate::flow::run_step(project.path(), &pending);
        assert!(ok, "{page}");
        let card = crate::rea::method_view::preview("inspect_binary", &page).unwrap();
        assert!(!card.partial && card.text.contains("1 / 1"));
        let found = crate::actions::method_choices("inspect_binary", &page);
        assert_eq!(found[0].command, r#"@rea "/workspace/my notes.apk" /dex 0 classes17.dex "#);
        assert_eq!(choices[0].command, r#"@rea "/workspace/my notes.apk" /dex 0 classes2.dex "#);
        let selected = crate::actions::rea_initial_action(&choices[0].command).unwrap();
        let (ok, body) = crate::flow::run_step(project.path(), &selected);
        assert!(ok && body.contains("return v0;"), "{body}");
        assert_eq!(report["pending_entries"], json!(["classes17.dex"]));
    }

    #[test]
    fn focuses_on_method_beyond_both_apk_preview_limits() {
        let mut dex = sample_dex();
        dex.resize(700, 0);
        for (at, value) in [(32,700u32),(88,41),(92,200),(148,540)] {
            dex[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        dex[542] = 41;
        for i in 1..=40 { dex[544 + i*3] = 1; }
        dex[666..668].copy_from_slice(&[0xac,1]);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app.dex"), &dex).unwrap();
        let zip = sample_zip(&[("classes.dex",sample_dex()),("classes2.dex",sample_dex()),
            ("classes3.dex",sample_dex()),("classes4.dex",sample_dex()),("classes5.dex",dex)]);
        std::fs::write(project.path().join("app.apk"), zip).unwrap();
        let action = crate::actions::rea_initial_action(r#"@rea "/workspace/app.apk" /metodo TEST"#).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok, "{output}");
        let search: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(search["dex_count"], 5);
        assert_eq!(search["pages"][4]["dex"], "classes5.dex");
        assert_eq!(search["pages"][4]["search"]["next_dex_start"], 20);
        assert_eq!(search["match_count"], 24);
        let mut choices = crate::actions::method_choices("inspect_binary", &output);
        for start in [20, 40] {
            let next = choices.iter().find(|item| item.kind == "next").unwrap();
            assert!(next.command.contains(&format!("/page {start} classes5.dex")));
            let action = crate::actions::rea_initial_action(&next.command).unwrap();
            let (ok, page) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{page}");
            choices = crate::actions::method_choices("inspect_binary", &page);
        }
        assert_eq!(choices.len(), 1);
        let selected = crate::actions::rea_initial_action(&choices[0].command).unwrap();
        let (ok, method) = crate::flow::run_step(project.path(), &selected);
        assert!(ok && method.contains("return v0;"), "{method}");
        let view = super::super::method_view::preview("inspect_binary", &method).unwrap();
        assert!(view.kind == crate::rea::method_view::PreviewKind::Pseudo && !view.partial);
        assert_eq!(view.title, "test · classes5.dex · #40");
        assert_eq!(view.text, "v0 = 5;\nreturn v0;");
        let action = crate::actions::rea_initial_action("@rea /workspace/app.dex /method test").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("next_dex_start"), "{output}");
        let query = |path: &str, entry: Option<&str>, index: u32| {
            let tool = json!({"name":"inspect_binary","arguments":{"path":path,
                "dex_method_index":index,"dex_entry":entry}});
            let parsed = crate::actions::parse_reply(&format!("<programming-with-anything-tool>{tool}</programming-with-anything-tool>"));
            crate::flow::run_step(project.path(), &parsed.actions[0])
        };
        for (path, entry) in [("/workspace/app.dex",None),("/workspace/app.apk",Some("classes5.dex"))] {
            let mut start = 0;
            let mut indices = Vec::new();
            for _ in 0..3 {
                let tool = json!({"name":"inspect_binary","arguments":{"path":path,
                    "dex_method_query":"EsT","dex_entry":entry,"dex_start":start}});
                let parsed = crate::actions::parse_reply(&format!("<programming-with-anything-tool>{tool}</programming-with-anything-tool>"));
                let (ok, output) = crate::flow::run_step(project.path(), &parsed.actions[0]);
                assert!(ok, "{output}");
                let page: Value = serde_json::from_str(&output).unwrap();
                let search = &page["search"];
                for item in search["matches"].as_array().unwrap() {
                    let index = item["method_index"].as_u64().unwrap() as u32;
                    assert_eq!(item["has_code"], index == 40);
                    indices.push(index);
                }
                if search["next_dex_start"].is_null() { break; }
                start = search["next_dex_start"].as_u64().unwrap() as u32;
            }
            assert_eq!(indices, (0..41).collect::<Vec<_>>());
            let (ok, output) = query(path, entry, *indices.last().unwrap());
            assert!(ok, "{output}");
            let report: Value = serde_json::from_str(&output).unwrap();
            let methods = &report["code"]["methods"];
            assert_eq!(methods.as_array().unwrap().len(), 1);
            assert_eq!(methods[0]["method_index"], 40);
            assert_eq!(methods[0]["code"]["pseudocode"][1], "return v0;");
            assert!(!query(path, entry, 41).0);
        }
        assert!(!query("/workspace/app.apk", None, 0).0);
        assert!(!query("/workspace/app.apk", Some("classes6.dex"), 0).0);
        assert!(!query("/workspace/app.dex", Some("classes.dex"), 0).0);
    }

    #[test]
    fn links_calls_across_dex_files_only_for_unique_signatures() {
        let mut source = sample_dex();
        source.resize(300, 0);
        for (at, value) in [(32,300u32),(56,4),(60,200),(64,2),(68,216),(72,1),
            (76,224),(88,2),(92,236),(200,164),(204,260),(208,270),(212,280),
            (216,1),(220,2),(228,1),(248,3),(184,4)] {
            source[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        source[260..269].copy_from_slice(b"\x07LNotes;\0");
        source[270..273].copy_from_slice(b"\x01V\0");
        source[280..286].copy_from_slice(b"\x04save\0");
        source[188..196].copy_from_slice(&[0x71,0,1,0,0,0,0x0e,0]);
        let mut target = source.clone();
        target[240] = 3;
        target[184] = 1;
        target[188] = 0x0e;
        let project = tempfile::tempdir().unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/notes.apk llamadas").unwrap();
        let inspect = |entries: &[(&str, Vec<u8>)]| {
            std::fs::write(project.path().join("notes.apk"), sample_zip(entries)).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            output
        };
        let mut local = source.clone();
        local.resize(332, 0);
        local[32..36].copy_from_slice(&332u32.to_le_bytes());
        local[148..152].copy_from_slice(&300u32.to_le_bytes());
        local[300..312].copy_from_slice(&[0, 0, 2, 0, 0, 1, 0xac, 1, 1, 1, 0xb8, 2]);
        local[324..328].copy_from_slice(&1u32.to_le_bytes());
        local[328] = 0x0e;
        std::fs::write(project.path().join("notes.dex"), local).unwrap();
        let inspect_method = |request: &str| {
            let step = crate::actions::rea_initial_action(request).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &step);
            assert!(ok, "{output}");
            output
        };
        let selected = inspect_method("@rea /workspace/notes.dex /dex 0");
        let calls = crate::actions::method_choices("inspect_binary", &selected);
        assert_eq!(calls.len(), 1, "{selected}");
        assert_eq!(calls[0].command, "@rea \"/workspace/notes.dex\" /dex 1 ");
        let followed: Value = serde_json::from_str(&inspect_method(&calls[0].command)).unwrap();
        assert_eq!(followed["code"]["methods"][0]["name"], "save");
        let mut entries = vec![("classes.dex", source), ("classes2.dex", target.clone())];
        let report = inspect(&entries);
        assert!(report.contains("declared_method") && report.contains("declared_callers"), "{report}");
        let parsed: Value = serde_json::from_str(&report).unwrap();
        let link = &parsed["dex"][0]["analysis"]["code"]["references"][0]["declared_method"];
        assert_eq!(link["dex"], "classes2.dex");
        assert_eq!(link["method_index"], 0);
        let caller = &parsed["dex"][1]["analysis"]["code"]["methods"][0]["declared_callers"][0];
        assert_eq!(caller["dex"], "classes.dex");
        assert_eq!(caller["offset_code_units"], 0);
        let choices = crate::actions::method_choices("inspect_binary", &report);
        let origin = choices.iter().find(|c| c.kind == "dex_caller").unwrap();
        assert!(origin.command.ends_with("/dex 0 classes.dex "));
        assert!(origin.label.contains("→ save"));
        assert!(!origin.label.contains("0x"));
        let source = inspect_method(&origin.command);
        let preview = crate::rea::method_view::preview("inspect_binary", &source).unwrap();
        assert_eq!(preview.references.as_deref(), Some("+0x0000 → save · DEX #1"));
        let call = choices.iter().find(|c| c.kind == "dex_call").unwrap();
        assert!(call.command.ends_with("/dex 0 classes2.dex "));
        let follow = crate::actions::rea_initial_action(&call.command).unwrap();
        let (ok, selected) = crate::flow::run_step(project.path(), &follow);
        assert!(ok, "{selected}");
        let selected: Value = serde_json::from_str(&selected).unwrap();
        assert_eq!(selected["code"]["methods"][0]["name"], "save");
        entries.push(("classes3.dex", target));
        let ambiguous = inspect(&entries);
        assert!(!ambiguous.contains("declared_method"));
        assert!(!crate::actions::method_choices("inspect_binary", &ambiguous).iter().any(|c| matches!(c.kind, "dex_call" | "dex_caller")));
        entries[2].1[228] = 0;
        assert!(inspect(&entries).contains("declared_method"));
    }

    #[test]
    fn ipa_streams_large_executable_and_bounds_misreported_sizes() {
        let mut binary = vec![0; 9 * 1024 * 1024];
        binary[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
        binary[4..8].copy_from_slice(&0x0100000cu32.to_le_bytes());
        let name = "Payload/Notes.app/Notes";
        let zip = sample_zip(&[(name, binary)]);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&zip).unwrap();
        let size = zip.len() as u64;
        let report = ipa(&mut file, size, "notes.ipa").unwrap();
        assert!(report.contains("Mach-O"), "{report}");
        let (_, offset, mut directory) = zip_directory(&mut file, size).unwrap();
        directory[24..28].copy_from_slice(&32u32.to_le_bytes());
        let mut sink = Vec::new();
        let error = copy_zip_entry(&mut file, &directory, offset, name, 1024 * 1024, &mut sink).unwrap_err();
        assert!(error.contains("size"));
        assert_eq!(sink.len(), 33);
    }

    #[test]
    fn ipa_bounds_privacy_keys_and_uses_bundle_name_fallback() {
        let mut xml = String::from(r#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Notes</string>
            <key>CFBundleName</key><string>Notes Mobile</string>
            <key>Nested</key><dict><key>NSContactsUsageDescription</key><string>ignored</string></dict>"#);
        for i in 0..40 {
            xml.push_str(&format!("<key>NSTest{i}UsageDescription</key><string>example</string>"));
        }
        xml.push_str("</dict></plist>");
        let mut fields = bundle_metadata(xml.as_bytes()).unwrap();
        fields["present"] = json!(true);
        assert_eq!(fields["usage_keys"].as_array().unwrap().len(), 32);
        assert_eq!(fields["usage_keys_truncated"], true);
        let report = json!({"format":"IPA","metadata":{"Notes.app":fields}});
        let view = crate::rea::method_view::preview("inspect_binary", &report.to_string()).unwrap();
        assert_eq!(view.title, "IPA · Notes Mobile");
        assert!(view.partial && !view.text.contains("NSContacts"));
    }

    #[test]
    fn bundle_declarations_ignore_unrelated_keys_and_bound_arrays() {
        let modes = (0..18).map(|n| format!("<string>mode{n}</string>")).collect::<String>();
        let xml = format!(r#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Notes</string>
            <key>CFBundleURLSchemes</key><array><string>wrong-root</string></array>
            <key>CFBundleURLTypes</key><array><dict>
              <key>unrelated</key><dict><key>CFBundleURLSchemes</key><array><string>nested</string></array></dict>
              <key>CFBundleURLSchemes</key><array>
                <string>1invalid</string><string>not a scheme</string><string>app+notes</string>
              </array>
            </dict></array>
            <key>UIBackgroundModes</key><array>{modes}</array>
        </dict></plist>"#);
        let fields = bundle_metadata(xml.as_bytes()).unwrap();
        assert_eq!(fields["CFBundleURLSchemes"], json!(["app+notes"]));
        assert_eq!(fields["UIBackgroundModes"].as_array().unwrap().len(), 16);
        assert_eq!(fields["declarations_partial"], true);
    }

    #[test]
    fn ipa_prioritizes_declared_executable_in_xml_and_binary() {
        let xml = br#"<?xml version="1.0"?><plist version="1.0"><dict>
            <key>nested</key><dict><key>CFBundleExecutable</key><string>wrong</string></dict>
            <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
            <key>UIBackgroundModes</key><array><string>fetch</string><string>audio</string></array>
            <key>CFBundleURLTypes</key><array>
              <dict><key>CFBundleURLName</key><string>Ignored</string>
                <key>CFBundleURLSchemes</key><array><string>notes</string><string>NOTES</string></array></dict>
              <dict><key>CFBundleURLSchemes</key><array><string>notes.sync</string></array></dict>
            </array>
            <key>CFBundleDisplayName</key><string>My Notes</string>
            <key>CFBundleShortVersionString</key><string>1.4</string>
            <key>CFBundleVersion</key><string>42</string>
            <key>MinimumOSVersion</key><string>16.0</string>
            <key>NSCameraUsageDescription</key><string>attach a photo</string>
            <key>NSMicrophoneUsageDescription</key><string></string>
            <key>CFBundleExecutable</key><string>Notes.Core</string>
            <key>CFBundleIdentifier</key><string>org.test.notes</string></dict></plist>"#;
        let mut binary = Vec::new();
        plist::Value::from_reader_xml(&xml[..]).unwrap().to_writer_binary(&mut binary).unwrap();
        for data in [xml.to_vec(), binary] {
            let zip = sample_zip(&[("Payload/A.app/A", vec![]),
                ("Payload/A.app/Notes.Core", vec![]), ("Payload/A.app/Info.plist", data)]);
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(&zip).unwrap();
            let output = ipa(&mut file, zip.len() as u64, "notes.ipa").unwrap();
            let result: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(result["metadata"]["A.app"]["CFBundleIdentifier"], "org.test.notes");
            assert_eq!(result["metadata"]["A.app"]["present"], true);
            assert_eq!(result["metadata"]["A.app"]["usage_keys"], json!(["NSCameraUsageDescription"]));
            let preview = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
            assert!(preview.kind == crate::rea::method_view::PreviewKind::Bundle && preview.title.contains("My Notes"));
            assert!(preview.text.contains("1.4 (42)") && preview.text.contains("iOS ≥ 16.0"));
            assert!(preview.text.contains("NSCameraUsageDescription"));
            assert!(preview.partial && preview.text.contains("× Mach-O"));
            assert_eq!(result["metadata"]["A.app"]["CFBundleURLSchemes"], json!(["notes", "notes.sync"]));
            assert!(preview.text.contains("CFBundleSupportedPlatforms · iPhoneOS"));
            assert!(preview.text.contains("UIBackgroundModes · fetch, audio"));
            assert!(preview.text.contains("CFBundleURLSchemes · notes, notes.sync"));
            assert!(!output.contains("Ignored"));
            assert!(!output.contains("attach a photo"));
            assert_eq!(result["candidates"][0]["path"], "Payload/A.app/Notes.Core");
        }
        assert!(bundle_metadata(&String::from_utf8_lossy(xml).replace("Notes.Core", "../app").into_bytes()).is_err());
    }

    #[test]
    fn ipa_component_choices_reach_omitted_extensions_and_reject_stale_ids() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("My Notes.ipa");
        let info = br#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Core</string>
            <key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key>
            <string>com.apple.share-services</string></dict></dict></plist>"#;
        let mut binary = vec![0u8;32];
        binary[..8].copy_from_slice(&[0xcf,0xfa,0xed,0xfe,0x0c,0,0,1]);
        let mut files = vec![("Payload/Notes.app/Info.plist".to_owned(),info.to_vec()),
            ("Payload/Notes.app/Core".to_owned(),binary.clone())];
        for index in 1..=9 {
            let folder = format!("Payload/Notes.app/PlugIns/Share {index}.appex");
            files.push((format!("{folder}/Info.plist"),info.to_vec()));
            files.push((format!("{folder}/Core"),binary.clone()));
        }
        let entries: Vec<_> = files.iter().map(|(k,v)| (k.as_str(),v.clone())).collect();
        std::fs::write(&file, sample_zip(&entries)).unwrap();
        let run = |draft: &str| {
            let action = crate::actions::rea_initial_action(draft).unwrap();
            crate::flow::run_step(project.path(), &action)
        };
        let draft = r#"@rea "/workspace/My Notes.ipa""#;
        let (ok, report) = run(draft);
        assert!(ok);
        let choices = crate::actions::method_choices("inspect_binary", &report);
        assert_eq!(choices.len(),10);
        let item = choices.iter().find(|c| c.label.contains("Share 9.appex")).unwrap();
        assert_eq!(crate::actions::rea_command_target(&item.command), Some(draft));
        let (ok, output) = run(&item.command);
        assert!(ok, "{output}");
        let result: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["candidates"].as_array().unwrap().len(),1);
        assert_eq!(result["candidates"][0]["path"],"Payload/Notes.app/PlugIns/Share 9.appex/Core");
        let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
        assert!(card.text.contains("Share 9.appex") && card.text.contains("ARM64") && !card.partial);
        assert!(!card.text.contains("Share 8.appex"));
        std::fs::write(&file, sample_zip(&entries[2..])).unwrap();
        let (ok, error) = run(&item.command);
        assert!(!ok && error.contains("changed"), "{error}");
    }

    #[test]
    fn ipa_chat_separates_extensions_from_host_and_ignores_nested_decoys() {
        let project = tempfile::tempdir().unwrap();
        let host = br#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>ZNotes</string></dict></plist>"#;
        let plugin = br#"<plist version="1.0"><dict>
            <key>CFBundleExecutable</key><string>Share.Core</string>
            <key>NSExtension</key><dict>
              <key>NSExtensionAttributes</key><dict>
                <key>NSExtensionPointIdentifier</key><string>nested.decoy</string>
              </dict>
              <key>NSExtensionPointIdentifier</key><string>com.apple.share-services</string>
            </dict></dict></plist>"#;
        let mut binary = Vec::new();
        plist::Value::from_reader_xml(&plugin[..]).unwrap().to_writer_binary(&mut binary).unwrap();
        let mut macho = vec![0u8; 32];
        macho[..8].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1]);
        let mut extension = macho.clone();
        extension[4] = 7;
        extension[16..20].copy_from_slice(&2u32.to_le_bytes());
        extension[20..24].copy_from_slice(&128u32.to_le_bytes());
        for (kind, at, name) in [
            (0x8000001cu32, 12usize, "@executable_path/../../Frameworks"),
            (0xcu32, 24usize, "@rpath/Shared.framework/Shared"),
        ] {
            let mut command = [0u8; 64];
            command[..4].copy_from_slice(&kind.to_le_bytes());
            command[4..8].copy_from_slice(&64u32.to_le_bytes());
            command[8..12].copy_from_slice(&(at as u32).to_le_bytes());
            command[at..at + name.len()].copy_from_slice(name.as_bytes());
            extension.extend(command);
        }
        let action = crate::actions::rea_initial_action(r#"@rea "/workspace/Notes.ipa""#).unwrap();
        for info in [plugin.to_vec(), binary] {
            let zip = sample_zip(&[
                ("Payload/A.app/PlugIns/Share.appex/Info.plist", info),
                ("Payload/A.app/PlugIns/Share.appex/Share.Core", extension.clone()),
                ("Payload/A.app/Info.plist", host.to_vec()),
                ("Payload/A.app/ZNotes", macho.clone()),
                ("Payload/A.app/Frameworks/Shared.framework/Shared", macho.clone()),
                ("Payload/A.app/Other/Ignore.appex/Info.plist", plugin.to_vec()),
            ]);
            std::fs::write(project.path().join("Notes.ipa"), zip).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            let report: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(report["extension_count"], 1);
            assert_eq!(report["metadata"]["A.app/PlugIns/Share.appex"]["parent_app"], "A.app");
            assert_eq!(report["candidates"][0]["path"], "Payload/A.app/ZNotes");
            assert!(report["candidates"][1]["binary"].is_object());
            let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
            assert_eq!(card.title, "IPA · ZNotes");
            assert!(card.text.contains("NSExtension · com.apple.share-services"));
            let (app, plugin) = card.text.split_once("\n\n").unwrap();
            assert!(app.contains("ARM64") && !app.contains("x86_64"));
            assert!(plugin.contains("x86_64") && !plugin.contains("ARM64"));
            assert!(plugin.contains("ZIP · Payload/A.app/Frameworks/Shared.framework/Shared"));
            assert!(!app.contains("Shared.framework"));
            assert!(!card.partial);
            assert!(!output.contains("nested.decoy"));
        }
    }

    #[test]
    fn ipa_chat_inspects_bundle_and_rejects_duplicate_candidates() {
        let mut binary = vec![0u8; 32];
        binary[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
        binary[4..8].copy_from_slice(&0x0100000cu32.to_le_bytes());
        let name = "Payload/Notes.app/Notes";
        let project = tempfile::tempdir().unwrap();
        let path = project.path().join("notes.ipa");
        std::fs::write(&path, sample_zip(&[(name, binary.clone())])).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/notes.ipa analiza").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains(name) && output.contains("Mach-O"), "{output}");
        std::fs::write(&path, sample_zip(&[(name, binary.clone()), (name, binary)])).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(!ok && output.contains("duplicate"), "{output}");
    }

    #[test]
    fn validates_overlay_metadata_and_crc_independently() {
        let dir = tempfile::tempdir().unwrap();
        let apk = dir.path().join("org.example.apk");
        let xml = super::super::manifest::sample_xml(true);
        let table = vec![11, 22, 33];
        let expected = format!("0x{:08x}", crc32(&xml) ^ crc32(&table));
        let entries = [("AndroidManifest.xml", xml), ("resources.arsc", table)];
        let mut zip = sample_zip(&entries);
        std::fs::write(&apk, &zip).unwrap();
        let check = |package: &str, target: &str, crc: &str| super::check_overlay(&apk, package, target, crc);
        assert_eq!(check("org.example", "org.notes", &expected).unwrap(), entries[1].1);
        assert_eq!(check("other", "org.notes", &expected), Err("overlay_package_mismatch"));
        assert_eq!(check("org.example", "other", &expected), Err("overlay_target_mismatch"));
        assert_eq!(check("org.example", "org.notes", "wrong"), Err("overlay_crc_mismatch"));
        let central = zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        zip[central + 16] ^= 1;
        std::fs::write(&apk, zip).unwrap();
        assert_eq!(check("org.example", "org.notes", &expected), Err("overlay_zip_crc_mismatch"));
    }

    pub(crate) fn sample_overlay() -> (Vec<u8>, u32) {
        let xml = super::super::manifest::sample_xml(true);
        let table = super::super::resources::sample_table();
        let crc = crc32(&xml) ^ crc32(&table);
        (sample_zip(&[("AndroidManifest.xml", xml), ("resources.arsc", table)]), crc)
    }

    fn sample_zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut zip = Vec::new();
        let mut directory = Vec::new();
        for (name, data) in entries {
            let offset = zip.len() as u32;
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(data).unwrap();
            let compressed = encoder.finish().unwrap();
            let mut local = [0u8; 30];
            local[..4].copy_from_slice(b"PK\x03\x04");
            local[8..10].copy_from_slice(&8u16.to_le_bytes());
            local[14..18].copy_from_slice(&crc32(data).to_le_bytes());
            local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
            zip.extend(local);
            zip.extend(name.as_bytes());
            zip.extend(&compressed);
            let mut central = [0u8; 46];
            central[..4].copy_from_slice(b"PK\x01\x02");
            central[10..12].copy_from_slice(&8u16.to_le_bytes());
            central[16..20].copy_from_slice(&crc32(data).to_le_bytes());
            central[20..24].copy_from_slice(&(compressed.len() as u32).to_le_bytes());
            central[24..28].copy_from_slice(&(data.len() as u32).to_le_bytes());
            central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            central[42..46].copy_from_slice(&offset.to_le_bytes());
            directory.extend(central);
            directory.extend(name.as_bytes());
        }
        let central_offset = zip.len();
        zip.extend(&directory);
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[8..10].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        end[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        end[12..16].copy_from_slice(&(directory.len() as u32).to_le_bytes());
        end[16..20].copy_from_slice(&(central_offset as u32).to_le_bytes());
        zip.extend(end);
        zip
    }

    #[test]
    fn dex_lists_class_descriptors_and_reports_invalid_indices() {
        let mut bytes = sample_dex();
        bytes.resize(220, 0);
        for (at, value) in [
            (32, 220u32),
            (56, 2),
            (60, 192),
            (64, 1),
            (68, 200),
            (192, 164),
            (196, 204),
            (200, 1),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[204..218].copy_from_slice(b"\x0cLnotes/Note;\0");
        let result: Value = serde_json::from_str(
            &dex(
                &mut std::io::Cursor::new(&bytes),
                bytes.len() as u64,
                "notes.dex",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            result["class_names"]["entries"][0]["descriptor"],
            "Lnotes/Note;"
        );
        let project = tempfile::tempdir().unwrap();
        let zip = sample_zip(&[("classes.dex", bytes.clone()), ("classes2.dex", bytes.clone())]);
        std::fs::write(project.path().join("My Notes.apk"), zip).unwrap();
        let report = json!({"path":"/workspace/My Notes.apk","format":"APK (ZIP directory)",
            "manifest":{"launchers":{"entries":[{"activity":"notes.Note","component":"notes.Icon"},
                {"activity":"notes.Note"},{"activity":"bad /dex 1"}]}}});
        let choices = crate::actions::method_choices("inspect_binary", &report.to_string());
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].kind, "launcher");
        assert_eq!(choices[0].label, "notes.Note");
        assert_eq!(choices[1].kind, "browse");
        assert!(choices[1].command.ends_with("/method * "));
        for (class, expected) in [("notes.Note", 2), ("notes.note", 0), ("notes.Not", 0)] {
            let request = choices[0].command.replace("notes.Note", class);
            let action = crate::actions::rea_initial_action(&request).unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            let search: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(search["match_count"], expected, "{output}");
            if expected > 0 {
                let methods = crate::actions::method_choices("inspect_binary", &output);
                assert_eq!(methods.len(), 2);
                assert!(!methods[1].label.contains('#'));
                assert!(methods[1].command.contains("/dex 0 classes2.dex"));
            }
        }
        bytes[204..219].copy_from_slice(b"\x0cLnotes/\xc3\x91ote;\0");
        let unicode: Value = serde_json::from_str(
            &dex(&mut std::io::Cursor::new(&bytes), bytes.len() as u64, "notes.dex").unwrap(),
        ).unwrap();
        assert_eq!(unicode["class_names"]["entries"][0]["descriptor"], "Lnotes/Ñote;");
        assert_eq!(unicode["strings"][1]["text"], "Lnotes/Ñote;");
        bytes[124..128].copy_from_slice(&2u32.to_le_bytes());
        let result: Value = serde_json::from_str(
            &dex(
                &mut std::io::Cursor::new(&bytes),
                bytes.len() as u64,
                "bad.dex",
            )
            .unwrap(),
        )
        .unwrap();
        assert!(result["class_names"]["error"]
            .as_str()
            .unwrap()
            .contains("out of bounds"));
    }

    #[test]
    fn apk_idmap_crc_checks_entries_individually_even_when_xor_is_unchanged() {
        let manifest = super::super::manifest::sample_manifest();
        let table = super::super::resources::sample_table();
        let expected = format!("0x{:08x}", crc32(&manifest) ^ crc32(&table));
        let mut zip = sample_zip(&[("AndroidManifest.xml", manifest), ("resources.arsc", table)]);
        let inspect = |zip: &[u8]| {
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(zip).unwrap();
            let output = apk(&mut file, zip.len() as u64, "Notes.apk").unwrap();
            let value: Value = serde_json::from_str(&output).unwrap();
            value["manifest"]["idmap_crc"].clone()
        };
        let valid = inspect(&zip);
        assert_eq!(valid["computed"], expected);
        assert_eq!(valid["manifest_matches"], true);
        assert_eq!(valid["table_matches"], true);
        let directory = le32(&zip,zip.len()-6) as usize;
        zip[directory+16] ^= 1;
        zip[directory+46+"AndroidManifest.xml".len()+16] ^= 1;
        let invalid = inspect(&zip);
        assert_eq!(invalid["declared"], expected);
        assert_eq!(invalid["manifest_matches"], false);
        assert_eq!(invalid["table_matches"], false);
    }

    #[test]
    fn apk_chat_uses_only_matching_overlay_snapshot_when_requested() {
        let dir = tempfile::tempdir().unwrap();
        let zip = sample_zip(&[("AndroidManifest.xml",super::super::manifest::sample_manifest())]);
        std::fs::write(dir.path().join("My Notes.apk"),zip).unwrap();
        let run = |suffix: &str| {
            let request = format!(r#"@rea "/workspace/My Notes.apk" {suffix}"#);
            let action = crate::actions::rea_initial_action(&request).unwrap();
            crate::flow::run_step(dir.path(),&action)
        };
        assert!(!run("/overlays").0);
        let path = dir.path().join("My Notes.apk.overlays");
        std::fs::write(&path,"other\n[x] private.name\n\norg.example\r\n[x] base\r\n[ ] disabled\r\n--- unknown\r\n[x] notes:theme\n").unwrap();
        assert!(!run("").1.contains("overlay_snapshot"));
        let (ok,output) = run("/overlays");
        assert!(ok && !output.contains("private.name"),"{output}");
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["overlay_snapshot"]["enabled_highest_first"],json!(["notes:theme","base"]));
        assert_eq!(report["overlay_snapshot"]["disabled_count"],1);
        let view = crate::rea::method_view::preview("inspect_binary",&output).unwrap();
        assert!(view.partial && view.text.contains("1. notes:theme"));
        std::fs::write(path,"org.unrelated\n[x] base").unwrap();
        assert!(!run("/overlays").0);
    }

    #[test]
    fn apk_chat_resolves_compact_entries_in_sparse_and_offset16_tables() {
        let project = tempfile::tempdir().unwrap();
        for (flags, index) in [(1u8, 0xfffeu32), (2, 0)] {
            let mut manifest = super::super::manifest::sample_manifest();
            let len = manifest.len();
            manifest[len - 12..len - 8].copy_from_slice(&u32::MAX.to_le_bytes());
            manifest[len - 5] = 1;
            manifest[len - 4..].copy_from_slice(&(0x7f010000 | index).to_le_bytes());
            let mut table = super::super::resources::sample_table();
            let start = table.len() - 44;
            let ty = &mut table[start..];
            ty[9] = flags;
            ty[24..26].copy_from_slice(&(index as u16).to_le_bytes());
            ty[28..36].copy_from_slice(&[0, 0, 8, 3, 0, 0, 0, 0]);
            let zip = sample_zip(&[("AndroidManifest.xml", manifest), ("resources.arsc", table)]);
            std::fs::write(project.path().join("Notes.apk"), zip).unwrap();
            let action = crate::actions::rea_initial_action("@rea /workspace/Notes.apk /locale es-EC").unwrap();
            let (ok, output) = crate::flow::run_step(project.path(), &action);
            assert!(ok, "{output}");
            let report: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(report["manifest"]["elements"][0]["resource_references"][0]["selected_value"], "Demo");
            let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
            assert_eq!(card.title, "APK · Demo");
        }
    }

    #[test]
    fn apk_analyzes_multiple_compressed_dex_and_resolves_manifest_resource() {
        let mut manifest = super::super::manifest::sample_manifest();
        let len = manifest.len();
        manifest[len - 12..len - 8].copy_from_slice(&u32::MAX.to_le_bytes());
        manifest[len - 5] = 1;
        manifest[len - 4..].copy_from_slice(&0x7f010000u32.to_le_bytes());
        let mut unicode_dex = sample_dex();
        unicode_dex[164..171].copy_from_slice(b"\x04caf\xc3\xa9\0");
        let zip = sample_zip(&[
            ("AndroidManifest.xml", manifest),
            ("classes.dex", sample_dex()),
            ("classes2.dex", unicode_dex),
            ("resources.arsc", super::super::resources::sample_table()),
        ]);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&zip).unwrap();
        let result: Value =
            serde_json::from_str(&apk(&mut file, zip.len() as u64, "app.apk").unwrap()).unwrap();
        assert_eq!(result["dex_entry_count"], 2);
        assert_eq!(result["dex"][1]["analysis"]["strings"][0]["text"], "café");
        assert_eq!(result["dex"][1]["analysis"]["code"]["methods"][0]["name"], "café");
        assert_eq!(
            result["dex"][1]["analysis"]["code"]["methods"][0]["code"]["pseudocode"][1],
            "return v0;"
        );
        assert_eq!(
            result["manifest"]["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app.apk"), &zip).unwrap();
        let parsed = crate::actions::parse_reply(
            "<programming-with-anything-tool>{\"name\":\"inspect_binary\",\"arguments\":{\"path\":\"/workspace/app.apk\"}}</programming-with-anything-tool>",
        );
        assert_eq!(parsed.actions.len(), 1);
        let (ok, output) = crate::flow::run_step(project.path(), &parsed.actions[0]);
        assert!(
            ok && output.contains("resolved_default") && output.contains("return v0;"),
            "{output}"
        );
        let buttons = crate::actions::method_choices("inspect_binary", &output);
        assert_eq!(buttons.len(), 4);
        assert!(buttons[2].label.contains("café"));
        assert_eq!(buttons[3].kind, "browse");
        let action = crate::actions::rea_initial_action(&buttons[3].command).unwrap();
        let (ok, page) = crate::flow::run_step(project.path(), &action);
        assert!(ok, "{page}");
        let methods = crate::actions::method_choices("inspect_binary", &page);
        assert_eq!(methods[0].command, buttons[2].command);
        let action = crate::actions::rea_initial_action(&buttons[2].command).unwrap();
        let (ok, body) = crate::flow::run_step(project.path(), &action);
        assert!(ok && body.contains("return v0;"), "{body}");
    }

    #[test]
    fn archive_budget_rejects_oversized_entries_before_extraction() {
        let zip = sample_zip(&[("a", vec![0; 128])]);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&zip).unwrap();
        let (_, offset, mut header) = zip_directory(&mut file, zip.len() as u64).unwrap();
        let mut budget = ArchiveBudget(200);
        assert_eq!(budget.open(&mut file, &header, offset, "a").unwrap().1, 128);
        assert!(budget.open(&mut file, &header, offset, "a").is_err());
        assert_eq!(budget.0, 72);
        header[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(ArchiveBudget::new().open(&mut file, &header, offset, "a").is_err());
    }

    #[test]
    #[ignore = "Set REA_SAMPLE_APK to a benchmark APK containing classes.dex and an ELF library"]
    fn benchmark_apk_streaming() {
        let path = std::path::PathBuf::from(std::env::var_os("REA_SAMPLE_APK").unwrap());
        let mut file = File::open(&path).unwrap();
        let size = file.metadata().unwrap().len();
        let output = apk(&mut file, size, "benchmark.apk").unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert!(report["dex"][0]["analysis"].is_object(), "{output}");
        assert!(report["native_libraries"][0]["analysis"].is_object(), "{output}");
        assert!(apk_package(&path).is_ok());
    }

    #[test]
    #[ignore = "Set REA_SAMPLE_IPA to an IPA containing a declared Mach-O executable"]
    fn benchmark_ipa_streaming() {
        let path = std::path::PathBuf::from(std::env::var_os("REA_SAMPLE_IPA").unwrap());
        let output = super::super::inspect(&path, "/workspace/benchmark.ipa").unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["format"], "IPA");
        assert!(report["components"].as_array().is_some_and(|items| !items.is_empty()), "{output}");
        assert!(report["candidates"].as_array().unwrap().iter().any(|item| {
            item["binary"]["format"].as_str().is_some_and(|format| format.starts_with("Mach-O"))
        }), "{output}");
    }

    #[test]
    fn apk_inspects_native_libraries_with_bounded_errors() {
        let mut elf = vec![0u8; 64];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        elf[18..20].copy_from_slice(&183u16.to_le_bytes());
        elf[24..32].copy_from_slice(&0x1234u64.to_le_bytes());
        let zip = sample_zip(&[("lib/arm64-v8a/libsample.so", elf), ("lib/x86/broken.so", b"bad".to_vec())]);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&zip).unwrap();
        let result: Value = serde_json::from_str(&apk(&mut file, zip.len() as u64, "app.apk").unwrap()).unwrap();
        assert_eq!(result["native_library_count"], 2);
        assert_eq!(result["native_libraries"][0]["analysis"]["machine"], "ARM64");
        assert_eq!(result["native_libraries"][0]["analysis"]["entry_point"], 0x1234);
        assert!(result["native_libraries"][1]["error"].as_str().unwrap().contains("not an ELF"));
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app.apk"), &zip).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app.apk inspecciona bibliotecas nativas").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("libsample.so") && output.contains("ARM64"), "{output}");
        let duplicate = sample_zip(&[("lib/x86/a.so", vec![]), ("lib/x86/a.so", vec![])]);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&duplicate).unwrap();
        assert!(apk(&mut file, duplicate.len() as u64, "duplicate.apk").unwrap_err().contains("Duplicate native"));
    }

    #[test]
    fn supplied_framework_and_split_apks_resolve_resources() {
        let project = tempfile::tempdir().unwrap();
        let mut manifest = super::super::manifest::sample_manifest();
        let len = manifest.len();
        manifest[len - 12..len - 8].copy_from_slice(&u32::MAX.to_le_bytes());
        manifest[len - 5] = 1;
        manifest[len - 4..].copy_from_slice(&0x01010000u32.to_le_bytes());
        let base = sample_zip(&[("AndroidManifest.xml", manifest)]);
        let mut framework_table = super::super::resources::sample_table();
        framework_table[60..64].copy_from_slice(&1u32.to_le_bytes());
        let framework = sample_zip(&[("resources.arsc", framework_table)]);
        let base_path = project.path().join("base.apk");
        let framework_path = project.path().join("framework.apk");
        std::fs::write(&base_path, base).unwrap();
        std::fs::write(&framework_path, framework).unwrap();
        let parsed = crate::actions::parse_reply(
            "<programming-with-anything-tool>{\"name\":\"inspect_binary\",\"arguments\":{\"path\":\"/workspace/base.apk\",\"resource_apks\":[\"/workspace/framework.apk\"]}}</programming-with-anything-tool>",
        );
        let (ok, text) = crate::flow::run_step(project.path(), &parsed.actions[0]);
        assert!(ok, "{text}");
        let result: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            result["manifest"]["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        let parsed = crate::actions::parse_reply(
            "<programming-with-anything-tool>{\"name\":\"inspect_binary\",\"arguments\":{\"path\":\"/workspace/base.apk\",\"resource_apks\":[\"/workspace/../outside.apk\"]}}</programming-with-anything-tool>",
        );
        assert!(!crate::flow::run_step(project.path(), &parsed.actions[0]).0);
    }

    #[test]
    fn dex_reads_tables_and_rejects_out_of_bounds() {
        let mut file = tempfile::tempfile().unwrap();
        let mut bytes = vec![0u8; 122];
        bytes[..8].copy_from_slice(b"dex\n035\0");
        bytes[32..36].copy_from_slice(&122u32.to_le_bytes());
        bytes[36..40].copy_from_slice(&112u32.to_le_bytes());
        bytes[40..44].copy_from_slice(&0x12345678u32.to_le_bytes());
        bytes[56..60].copy_from_slice(&1u32.to_le_bytes());
        bytes[60..64].copy_from_slice(&112u32.to_le_bytes());
        bytes[112..116].copy_from_slice(&116u32.to_le_bytes());
        bytes[116..].copy_from_slice(b"\x04test\0");
        file.write_all(&bytes).unwrap();
        let result: Value =
            serde_json::from_str(&dex(&mut file, 122, "/workspace/a.dex").unwrap()).unwrap();
        assert_eq!(result["tables"]["strings"]["count"], 1);
        assert_eq!(result["ascii_strings"][0]["text"], "test");
        bytes[60..64].copy_from_slice(&120u32.to_le_bytes());
        read_at(&mut file, 0, &mut [0; 0]).unwrap();
        file.write_all(&bytes).unwrap();
        assert!(dex(&mut file, 122, "a").is_err());
    }

    #[test]
    fn dex_decodes_method_from_class_data() {
        let mut bytes = vec![0u8; 192];
        bytes[..8].copy_from_slice(b"dex\n035\0");
        for (offset, value) in [
            (32, 192u32),
            (36, 112),
            (40, 0x12345678),
            (56, 1),
            (60, 112),
            (88, 1),
            (92, 116),
            (96, 1),
            (100, 124),
            (112, 164),
            (148, 156),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[156..164].copy_from_slice(&[0, 0, 1, 0, 0, 1, 0xac, 1]);
        bytes[164..170].copy_from_slice(b"\x04test\0");
        bytes[172..174].copy_from_slice(&1u16.to_le_bytes());
        bytes[184..188].copy_from_slice(&2u32.to_le_bytes());
        bytes[188..190].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[190..192].copy_from_slice(&0x000fu16.to_le_bytes());
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&bytes).unwrap();
        let result: Value =
            serde_json::from_str(&dex(&mut file, 192, "classes.dex").unwrap()).unwrap();
        assert_eq!(result["code"]["methods"][0]["name"], "test");
        assert_eq!(
            result["code"]["methods"][0]["code"]["pseudocode"],
            json!(["v0 = 5;", "return v0;"])
        );
    }

    #[test]
    fn apk_lists_manifest_and_dex_without_extracting() {
        let mut file = tempfile::tempfile().unwrap();
        let names = ["AndroidManifest.xml", "classes.dex"];
        let mut bytes = b"PK\x03\x04".to_vec();
        let offset = bytes.len();
        for name in names {
            let mut entry = [0u8; 46];
            entry[..4].copy_from_slice(b"PK\x01\x02");
            entry[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            bytes.extend_from_slice(&entry);
            bytes.extend_from_slice(name.as_bytes());
        }
        let directory_size = bytes.len() - offset;
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[8..10].copy_from_slice(&2u16.to_le_bytes());
        end[10..12].copy_from_slice(&2u16.to_le_bytes());
        end[12..16].copy_from_slice(&(directory_size as u32).to_le_bytes());
        end[16..20].copy_from_slice(&(offset as u32).to_le_bytes());
        bytes.extend_from_slice(&end);
        file.write_all(&bytes).unwrap();
        let result: Value =
            serde_json::from_str(&apk(&mut file, bytes.len() as u64, "app.apk").unwrap()).unwrap();
        assert_eq!(result["manifest_present"], true);
        assert_eq!(result["dex_entry_count"], 1);
        assert_eq!(result["entries"].as_array().unwrap().len(), 2);
        assert!(apk(&mut file, 4, "bad.apk").is_err());
    }

    #[test]
    fn apk_decodes_a_compressed_binary_manifest() {
        let manifest = super::super::manifest::sample_manifest();
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&manifest).unwrap();
        let compressed = encoder.finish().unwrap();
        let name = b"AndroidManifest.xml";
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(b"PK\x03\x04");
        local[8..10].copy_from_slice(&8u16.to_le_bytes());
        local[18..22].copy_from_slice(&(compressed.len() as u32).to_le_bytes());
        local[22..26].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
        local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        let mut zip = local.to_vec();
        zip.extend_from_slice(name);
        zip.extend_from_slice(&compressed);
        let central_offset = zip.len();
        let mut central = [0u8; 46];
        central[..4].copy_from_slice(b"PK\x01\x02");
        central[10..12].copy_from_slice(&8u16.to_le_bytes());
        central[20..24].copy_from_slice(&(compressed.len() as u32).to_le_bytes());
        central[24..28].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
        central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&central);
        zip.extend_from_slice(name);
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[8..10].copy_from_slice(&1u16.to_le_bytes());
        end[10..12].copy_from_slice(&1u16.to_le_bytes());
        end[12..16].copy_from_slice(&((central.len() + name.len()) as u32).to_le_bytes());
        end[16..20].copy_from_slice(&(central_offset as u32).to_le_bytes());
        zip.extend_from_slice(&end);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&zip).unwrap();
        let result: Value =
            serde_json::from_str(&apk(&mut file, zip.len() as u64, "app.apk").unwrap()).unwrap();
        assert_eq!(
            result["manifest"]["elements"][0]["attributes"]["package"],
            "org.example"
        );
        let card = crate::rea::method_view::preview("inspect_binary", &result.to_string()).unwrap();
        assert!(card.kind == crate::rea::method_view::PreviewKind::Android);
        assert_eq!(card.title, "APK · org.example");
    }

    #[test]
    fn uimage_chat_checks_independent_crcs_and_excludes_padding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.bin");
        let mut data = vec![0u8; 64];
        data[..4].copy_from_slice(&[0x27, 0x05, 0x19, 0x56]);
        data[12..16].copy_from_slice(&9u32.to_be_bytes());
        data[24..28].copy_from_slice(&0xcbf43926u32.to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(&data);
        data[4..8].copy_from_slice(&crc.sum().to_be_bytes());
        data.extend_from_slice(b"123456789pad");
        let inspect = |data: &[u8]| {
            std::fs::write(&path, data).unwrap();
            let action = crate::actions::rea_initial_action("@rea /workspace/notes.bin").unwrap();
            let (ok, output) = crate::flow::run_step(dir.path(), &action);
            assert!(ok, "{output}");
            let report: Value = serde_json::from_str(&output).unwrap();
            let view = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
            assert!(view.kind == crate::rea::method_view::PreviewKind::Firmware && view.text.contains("cbf43926"));
            report
        };
        let good = inspect(&data);
        assert_eq!(good["trailing_bytes"], 3);
        assert_eq!(good["header_crc32"]["status"], "match");
        assert_eq!(good["payload_crc32"]["status"], "match");
        data[64] ^= 1;
        let bad = inspect(&data);
        assert_eq!(bad["header_crc32"]["status"], "match");
        assert_eq!(bad["payload_crc32"]["status"], "mismatch");
        data[64] ^= 1;
        data[32] ^= 1;
        let bad = inspect(&data);
        assert_eq!(bad["header_crc32"]["status"], "mismatch");
        assert_eq!(bad["payload_crc32"]["status"], "match");
    }

    #[test]
    fn uimage_crc_spans_multiple_read_buffers() {
        let mut file = tempfile::tempfile().unwrap();
        let payload = vec![0x61; 131073];
        let mut header = [0u8; 64];
        header[..4].copy_from_slice(&[0x27, 0x05, 0x19, 0x56]);
        header[12..16].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        header[24..28].copy_from_slice(&0xcea419beu32.to_be_bytes());
        file.write_all(&header).unwrap();
        file.write_all(&payload).unwrap();
        let output = uimage(&mut file, payload.len() as u64 + 64, "large.bin").unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["payload_crc32"]["status"], "match");
        file.seek(SeekFrom::End(0)).unwrap();
        file.write_all(b"extra firmware data").unwrap();
        let size = file.metadata().unwrap().len();
        let output = uimage(&mut file, size, "large.bin").unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["payload_crc32"]["status"], "match");
        assert_eq!(report["trailing_bytes"], 19);
        let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
        assert!(card.partial && card.text.contains("+19 B"));
    }

    #[test]
    fn uimage_skips_oversized_payload_without_reading_it() {
        let mut file = tempfile::tempfile().unwrap();
        let mut header = [0u8;64];
        let size = 128u32 * 1024 * 1024 + 1;
        header[12..16].copy_from_slice(&size.to_be_bytes());
        file.write_all(&header).unwrap();
        let output = uimage(&mut file, u64::from(size) + 64, "large.bin").unwrap();
        let report: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(report["payload_crc32"]["status"], "skipped_size_limit");
        assert!(crate::rea::method_view::preview("inspect_binary", &output).unwrap().partial);
    }

    #[test]
    fn uimage_reads_big_endian_header_and_checks_payload() {
        let mut file = tempfile::tempfile().unwrap();
        let mut bytes = [0u8; 68];
        bytes[..4].copy_from_slice(&[0x27, 0x05, 0x19, 0x56]);
        bytes[12..16].copy_from_slice(&4u32.to_be_bytes());
        bytes[16..20].copy_from_slice(&0x8000u32.to_be_bytes());
        bytes[32..36].copy_from_slice(b"test");
        file.write_all(&bytes).unwrap();
        let result: Value = serde_json::from_str(&uimage(&mut file, 68, "image").unwrap()).unwrap();
        assert_eq!(result["load_address"], 0x8000);
        assert_eq!(result["name"], "test");
        assert!(uimage(&mut file, 66, "image").is_err());
    }
}

//! Bounded static binary inspection based on REA's target detection.
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[path = "rea_configuration.rs"]
mod configuration;
#[path = "rea_arm64.rs"]
mod arm64;
#[path = "rea_dex_code.rs"]
mod dex_code;
#[path = "rea_dex_links.rs"]
mod dex_links;
#[path = "rea_preview.rs"]
pub mod method_view;
#[path = "rea_dex_refs.rs"]
mod dex_refs;
#[path = "rea_dynamic.rs"]
mod dynamic;
#[path = "rea_elf.rs"]
mod elf;
#[path = "rea_formats.rs"]
mod formats;
#[path = "rea_report_pages.rs"]
pub(crate) mod report_pages;
#[path = "rea_dependencies.rs"]
pub(crate) mod dependencies;
pub(crate) use formats::ipa_component;
pub(crate) use formats::check_overlay;
#[cfg(test)]
pub(crate) use formats::tests::sample_overlay;
pub(crate) use formats::bundle_metadata;
#[path = "rea_idmap.rs"]
pub(crate) mod idmap;
#[path = "rea_javascript.rs"]
pub mod javascript;
#[path = "rea_manifest.rs"]
mod manifest;
#[path = "rea_macho.rs"]
mod macho;
#[path = "rea_pe.rs"]
mod pe;
#[path = "rea_trace.rs"]
mod trace;
#[path = "rea_runtime.rs"]
pub(crate) mod runtime;
#[path = "rea_android_boot.rs"]
mod android_boot;
#[path = "rea_android_lookup.rs"]
pub(crate) mod android_lookup;
#[path = "rea_x86.rs"]
mod x86;
#[path = "rea_resources.rs"]
pub(crate) mod resources;

// REA src/domain/binaryContainer.ts and src/domain/dosMz.ts, MIT, morluto.
fn has_elf_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
}
fn has_dos_mz_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MZ")
}

fn u16le(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
pub fn inspect(path: &Path, display: &str) -> Result<String, String> {
    inspect_with_config(path, display, None)
}

#[cfg(test)]
pub fn inspect_with_config(
    path: &Path,
    display: &str,
    resource_config_hex: Option<&str>,
) -> Result<String, String> {
    inspect_with_options(path, display, resource_config_hex, &[], &[], NativeMode::Inspect(None), None)
}

#[derive(Clone, Copy)]
pub enum DexQuery<'a> {
    Index(u32),
    Search(&'a str, u32),
    Batch(&'a str, &'a str),
}

#[derive(Clone, Copy)]
pub enum NativeMode {
    Inspect(Option<u64>),
    Dependencies,
}

impl NativeMode {
    fn address(self) -> Option<u64> {
        match self {
            Self::Inspect(address) => address,
            Self::Dependencies => None,
        }
    }

    fn dependencies_only(self) -> bool {
        matches!(self, Self::Dependencies)
    }
}

pub fn inspect_with_options(
    path: &Path,
    display: &str,
    resource_config_hex: Option<&str>,
    resource_apks: &[std::path::PathBuf],
    resource_package_map: &[resources::PackageRemap],
    native: NativeMode,
    method: Option<(DexQuery<'_>, Option<&str>)>,
) -> Result<String, String> {
    let code_address = native.address();
    if let Some(config) = resource_config_hex {
        if config.len() > 504
            || config.len() % 2 != 0
            || !config.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("resource_config_hex must be an even-length hexadecimal string of at most 504 characters.".into());
        }
    }
    let mut file = File::open(path).map_err(|e| format!("Cannot open {display}: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("The target must be a regular file.".into());
    }
    let mut header = [0u8; 64];
    let n = file.read(&mut header).map_err(|e| e.to_string())?;
    let b = &header[..n];
    if native.dependencies_only() && !has_elf_magic(b) && !has_dos_mz_magic(b)
        && !macho::matches(b) && !macho::matches_universal(b) {
        return Err("Dependencies require PE, ELF or Mach-O".into());
    }
    if let Some((index, entry)) = method {
        if code_address.is_some() || resource_config_hex.is_some() || !resource_apks.is_empty() || !resource_package_map.is_empty() {
            return Err("DEX method queries cannot include native or resource options".into());
        }
        if b.starts_with(b"dex\n") && entry.is_none() {
            return formats::dex_report(&mut file, metadata.len(), display, true, Some(index));
        }
        if !b.starts_with(b"PK\x03\x04") || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")) || (entry.is_none() && !matches!(index, DexQuery::Search(_, 0) | DexQuery::Batch(..))) {
            return Err("Omit dex_entry for standalone DEX. APK index lookups and search continuation require dex_entry".into());
        }
    }
    if code_address.is_some() && !has_elf_magic(b) && !has_dos_mz_magic(b) && !macho::matches(b) {
        return Err("code_address requires a standalone ELF, PE or thin Mach-O file.".into());
    }
    if b.starts_with(b"PK\x03\x04")
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("apk"))
    {
        return formats::apk_with_options(
            &mut file,
            metadata.len(),
            display,
            resource_config_hex,
            resource_apks,
            resource_package_map,
            method,
        );
    }
    if resource_config_hex.is_some()
        || !resource_apks.is_empty()
        || !resource_package_map.is_empty()
    {
        return Err("Resource options require an APK target.".into());
    }
    if b.starts_with(b"PK\x03\x04") && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ipa")) {
        return formats::ipa(&mut file, metadata.len(), display);
    }
    if b.starts_with(b"IDMP") {
        return idmap::inspect(&mut file, metadata.len(), display);
    }
    if b.starts_with(b"dex\n") && n >= 8 && metadata.len() >= 112 {
        return formats::dex(&mut file, metadata.len(), display);
    }
    if b.starts_with(&[0x27, 0x05, 0x19, 0x56]) {
        return formats::uimage(&mut file, metadata.len(), display);
    }
    if macho::matches(b) {
        return macho::inspect_mode(&mut file, metadata.len(), display, native);
    }
    if macho::matches_universal(b) && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("class")) {
        return macho::universal_mode(&mut file, metadata.len(), display, native);
    }
    let mut facts = json!({"path": display, "size_bytes": metadata.len(), "analysis": "static inspection", "based_on": "REA (morluto/rea), MIT"});
    if has_elf_magic(b) {
        facts["format"] = json!("ELF");
        facts["bits"] = match b.get(4) {
            Some(1) => json!(32),
            Some(2) => json!(64),
            _ => Value::Null,
        };
        facts["endianness"] = match b.get(5) {
            Some(1) => json!("little"),
            Some(2) => json!("big"),
            _ => Value::Null,
        };
        if n >= 20 {
            let machine = match b[5] {
                1 => u16::from_le_bytes([b[18], b[19]]),
                2 => u16::from_be_bytes([b[18], b[19]]),
                _ => 0,
            };
            facts["machine"] = json!(match machine {
                3 => "x86",
                62 => "x86_64",
                40 => "ARM",
                183 => "ARM64",
                243 => "RISC-V",
                _ => "unknown",
            });
        }
        match elf::inspect_mode(&mut file, metadata.len(), native) {
            Ok(details) => facts["elf_details"] = details,
            Err(error) => facts["elf_details_error"] = json!(error),
        }
    } else if has_dos_mz_magic(b) {
        facts["format"] = json!("DOS MZ");
        if let Some(offset) =
            u32le(b, 0x3c).filter(|&o| u64::from(o) + 24 <= metadata.len() && o <= 16 * 1024 * 1024)
        {
            let mut pe = [0u8; 24];
            if file.seek(SeekFrom::Start(u64::from(offset))).is_ok()
                && file.read_exact(&mut pe).is_ok()
                && pe.starts_with(b"PE\0\0")
            {
                facts["format"] = json!("PE");
                facts["machine"] = json!(match u16le(&pe, 4).unwrap_or(0) {
                    0x14c => "x86",
                    0x8664 => "x86_64",
                    0xaa64 => "ARM64",
                    0x1c4 => "ARM",
                    _ => "unknown",
                });
                facts["sections"] = json!(u16le(&pe, 6));
                match pe::inspect_mode(&mut file, metadata.len(), u64::from(offset), &pe, native) {
                    Ok(details) => facts["pe_details"] = details,
                    Err(error) => facts["pe_details_error"] = json!(error),
                }
            }
        }
        if code_address.is_some() && facts["format"] != "PE" {
            return Err("code_address requires a valid PE signature for MZ files.".into());
        }
    } else if b.starts_with(b"ANDROID!") || b.starts_with(b"VNDRBOOT") {
        let vendor = b.starts_with(b"VNDRBOOT");
        facts["format"] = json!(if vendor { "Android vendor boot image" } else { "Android boot image" });
        match android_boot::inspect(&mut file, metadata.len(), vendor) {
            Ok(layout) => facts["boot_layout"] = layout,
            Err(error) => {
                facts["scope"] = json!("header signature only; contents not decoded");
                facts["boot_layout_error"] = json!(error);
            }
        }
    } else if b.len() >= 8
        && &b[..4] == b"dex\n"
        && b[4..7].iter().all(u8::is_ascii_digit)
        && b[7] == 0
    {
        facts["format"] = json!("Android DEX");
        facts["dex_version"] = json!(String::from_utf8_lossy(&b[4..7]));
        facts["scope"] = json!("header signature only; bytecode not decoded");
    } else if b.starts_with(b"\0asm\x01\0\0\0") {
        facts["format"] = json!("WebAssembly");
    } else {
        facts["format"] = json!("unknown");
    }
    serde_json::to_string_pretty(&facts).map_err(|e| e.to_string())
}

pub fn search_strings(path: &Path, display: &str, query: &str) -> Result<String, String> {
    const SCAN_LIMIT: u64 = 16 * 1024 * 1024;
    const STRING_LIMIT: usize = 512;
    const RESULT_LIMIT: usize = 40;
    if query.is_empty()
        || query.len() > 128
        || !query.is_ascii()
        || query.bytes().any(|b| !(0x20..=0x7e).contains(&b))
    {
        return Err("Query must contain 1–128 printable ASCII characters.".into());
    }
    let file = File::open(path).map_err(|e| format!("Cannot open {display}: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("The target must be a regular file.".into());
    }
    let needle = query.to_ascii_lowercase();
    let mut reader = file.take(SCAN_LIMIT);
    let mut buf = [0u8; 8192];
    let mut text = Vec::with_capacity(STRING_LIMIT);
    let mut start = 0u64;
    let mut offset = 0u64;
    let mut truncated_string = false;
    let mut results = Vec::new();
    let mut clipped = false;
    loop {
        let count = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        for &byte in &buf[..count] {
            if (0x20..=0x7e).contains(&byte) {
                if text.is_empty() && !truncated_string {
                    start = offset;
                }
                if text.len() < STRING_LIMIT {
                    text.push(byte);
                } else {
                    truncated_string = true;
                    clipped = true;
                }
            } else {
                if !text.is_empty() {
                    let value = String::from_utf8_lossy(&text);
                    if value.to_ascii_lowercase().contains(&needle) {
                        if results.len() < RESULT_LIMIT {
                            results.push(json!({"offset": start, "text": value, "truncated": truncated_string}));
                        } else {
                            clipped = true;
                        }
                    }
                }
                text.clear();
                truncated_string = false;
            }
            offset += 1;
        }
    }
    if !text.is_empty() {
        let value = String::from_utf8_lossy(&text);
        if value.to_ascii_lowercase().contains(&needle) {
            if results.len() < RESULT_LIMIT {
                results.push(json!({"offset": start, "text": value, "truncated": truncated_string || offset < metadata.len()}));
            } else {
                clipped = true;
            }
        }
    }
    serde_json::to_string_pretty(&json!({"path":display,"query":query,"scanned_bytes":offset,"file_size_bytes":metadata.len(),"truncated":clipped || offset < metadata.len(),"limitations":"Printable ASCII only; at most 512 bytes per string and 40 matches. Text after a truncated string prefix is not searched.","matches":results})).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_rea_magic_detection_cases() {
        let cases: &[(&[u8], bool, bool)] = &[
            (&[], false, false),
            (b"M", false, false),
            (b"MZ", false, true),
            (b"\x7fEL", false, false),
            (b"\x7fELF", true, false),
            (b"\x7fELF\0", true, false),
            (b"MZ\0", false, true),
            (b"\0asm", false, false),
        ];
        for &(bytes, elf, mz) in cases {
            assert_eq!((has_elf_magic(bytes), has_dos_mz_magic(bytes)), (elf, mz));
        }
    }
    #[test]
    fn searches_ascii_strings_across_buffer_boundaries() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.bin");
        let mut bytes = vec![0u8; 8190];
        bytes.extend_from_slice(b"Hello Endpoint\0not included\0ENDPOINT-tail");
        std::fs::write(&p, bytes).unwrap();
        let v: Value =
            serde_json::from_str(&search_strings(&p, "/workspace/a.bin", "endpoint").unwrap())
                .unwrap();
        assert_eq!(v["matches"].as_array().unwrap().len(), 2);
        assert_eq!(v["matches"][0]["offset"], 8190);
        assert_eq!(v["matches"][1]["text"], "ENDPOINT-tail");
    }

    #[test]
    fn string_search_limits_results_and_rejects_non_ascii_queries() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("many.bin");
        std::fs::write(&p, b"match\0".repeat(45)).unwrap();
        let value: Value =
            serde_json::from_str(&search_strings(&p, "/workspace/many.bin", "match").unwrap())
                .unwrap();
        assert_eq!(value["matches"].as_array().unwrap().len(), 40);
        assert_eq!(value["truncated"], true);
        assert!(search_strings(&p, "/workspace/many.bin", "á").is_err());
        assert!(search_strings(&p, "/workspace/many.bin", "").is_err());
    }
    #[test]
    fn identifies_elf_and_truncated_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a");
        let mut b = [0u8; 20];
        b[..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[18] = 62;
        std::fs::write(&p, b).unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a").unwrap()).unwrap();
        assert_eq!(v["format"], "ELF");
        assert_eq!(v["machine"], "x86_64");
        std::fs::write(&p, b"\x7fEL").unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a").unwrap()).unwrap();
        assert_eq!(v["format"], "unknown");
    }
    #[test]
    fn identifies_pe_without_reading_the_whole_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.exe");
        let mut b = vec![0u8; 152];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c] = 128;
        b[128..132].copy_from_slice(b"PE\0\0");
        b[132..134].copy_from_slice(&0x8664u16.to_le_bytes());
        b[134..136].copy_from_slice(&3u16.to_le_bytes());
        std::fs::write(&p, b).unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a.exe").unwrap()).unwrap();
        assert_eq!(v["format"], "PE");
        assert_eq!(v["machine"], "x86_64");
        assert!(v["pe_details_error"].as_str().unwrap().contains("bounds"));
        assert_eq!(v["sections"], 3);
    }

    #[test]
    fn identifies_webassembly_and_dos_headers() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("program");
        for (bytes, format) in [
            (&b"\0asm\x01\0\0\0"[..], "WebAssembly"),
            (&b"MZ"[..], "DOS MZ"),
        ] {
            std::fs::write(&p, bytes).unwrap();
            let value: Value =
                serde_json::from_str(&inspect(&p, "/workspace/program").unwrap()).unwrap();
            assert_eq!(value["format"], format);
        }
    }

    #[test]
    fn identifies_android_and_firmware_signatures() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("target");
        for (bytes, format) in [
            (&b"ANDROID!"[..], "Android boot image"),
            (&b"VNDRBOOT"[..], "Android vendor boot image"),
            (&b"dex\n035\0"[..], "Android DEX"),
        ] {
            std::fs::write(&p, bytes).unwrap();
            let value: Value =
                serde_json::from_str(&inspect(&p, "/workspace/target").unwrap()).unwrap();
            assert_eq!(value["format"], format);
            assert!(value["scope"].as_str().unwrap().contains("only"));
        }
    }
    #[cfg(windows)]
    #[test]
    fn identifies_a_real_windows_executable() {
        let exe = std::env::current_exe().unwrap();
        let v: Value =
            serde_json::from_str(&inspect(&exe, "/workspace/test.exe").unwrap()).unwrap();
        assert_eq!(v["format"], "PE");
        let preview = method_view::preview("inspect_binary", &v.to_string()).unwrap();
        assert!(preview.title.contains("Programming with anything"));
        assert!(preview.kind == crate::rea::method_view::PreviewKind::Assembly && preview.title.contains("PE") && preview.text.starts_with("0x"));
        assert_eq!(v["machine"], "x86_64");
        assert_eq!(v["pe_details"]["version_info"]["ProductName"], "Programming with anything", "{}", v["pe_details"]["version_error"]);
        assert_eq!(v["pe_details"]["optional_header"]["format"], "PE32+");
        assert!(v["pe_details"]["optional_header"]["entry_point_rva"].as_u64().unwrap() > 0);
        assert!(v["pe_details"]["sections"].as_array().unwrap().iter().any(|s| s["name"] == ".text" && s["executable"] == true));
        assert!(v["pe_details"]["entry_section_index"].is_u64());
        assert!(v["pe_details"]["entry_disassembly"]["instructions"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(v["pe_details"]["imports"]["libraries"].as_array().is_some_and(|a| !a.is_empty()), "{}", v["pe_details"]);
    }

    #[cfg(windows)]
    #[test]
    fn inspects_real_windows_dll_exports() {
        let path = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("kernel32.dll");
        let result: Value = serde_json::from_str(&inspect(&path, "/workspace/kernel32.dll").unwrap()).unwrap();
        assert!(result["pe_details"]["exports"]["entries"].as_array().is_some_and(|entries| !entries.is_empty()), "{}", result["pe_details"]);
        assert!(result["pe_details"]["exports"]["name_count"].as_u64().unwrap() > 0);
    }
}

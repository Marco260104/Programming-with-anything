use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};

pub(super) fn inspect(
    file: &mut (impl Read + Seek),
    size: u64,
    vendor: bool,
) -> Result<Value, String> {
    let mut header = [0; 2128];
    let prefix_len = size.min(header.len() as u64) as usize;
    file.seek(SeekFrom::Start(0))
        .and_then(|_| file.read_exact(&mut header[..prefix_len]))
        .map_err(|error| error.to_string())?;
    if prefix_len < 44 {
        return Err("Truncated Android boot header".into());
    }
    let field = |offset| {
        u64::from(u32::from_le_bytes(
            header[offset..offset + 4].try_into().unwrap(),
        ))
    };
    let version = field(if vendor { 8 } else { 40 });
    let (header_size, declared_header, page) = match (vendor, version) {
        (true, 3) => (2112, field(2096), field(12)),
        (true, 4) => (2128, field(2096), field(12)),
        (false, 0) => (1632, 1632, field(36)),
        (false, 1) => (1648, field(1644), field(36)),
        (false, 2) => (1660, field(1644), field(36)),
        (false, 3) => (1580, field(20), 4096),
        (false, 4) => (1584, field(20), 4096),
        _ => return Err(format!("Unsupported Android boot header version {version}")),
    };
    if size < header_size || header_size != declared_header {
        return Err("Truncated or inconsistent Android boot header size".into());
    }
    if !page.is_power_of_two() || page > 65_536 || (!vendor && page < header_size) {
        return Err("Invalid Android boot page size".into());
    }
    let mut offset = header_size.div_ceil(page) * page;
    let mut sections = Vec::new();
    let mut section = |name: &str, length: u64, expected_offset: Option<u64>| {
        if length == 0 {
            return Ok(());
        }
        if expected_offset.is_some_and(|expected| expected != offset) || offset + length > size {
            return Err(format!("Invalid or truncated Android boot section {name}"));
        }
        sections.push(json!({"name": name, "offset": offset, "size_bytes": length}));
        offset += length.div_ceil(page) * page;
        Ok(())
    };
    if vendor {
        section("vendor_ramdisk", field(24), None)?;
        section("dtb", field(2100), None)?;
        if version == 4 {
            let table_size = field(2112);
            let entry_count = field(2116);
            let entry_size = field(2120);
            if (entry_count != 0 && entry_size < 108) || entry_count * entry_size != table_size {
                return Err("Invalid vendor ramdisk table size".into());
            }
            section("vendor_ramdisk_table", table_size, None)?;
            section("bootconfig", field(2124), None)?;
        }
    } else {
        section("kernel", field(8), None)?;
        section("ramdisk", field(if version < 3 { 16 } else { 12 }), None)?;
        if version < 3 {
            section("second_stage", field(24), None)?;
            if version >= 1 {
                let recovery_offset = u64::from_le_bytes(header[1636..1644].try_into().unwrap());
                section("recovery_dtbo_or_acpio", field(1632), Some(recovery_offset))?;
            }
            if version == 2 {
                section("dtb", field(1648), None)?;
            }
        } else if version == 4 {
            section("boot_signature", field(1580), None)?;
        }
    }
    Ok(
        json!({"header_version": version, "header_size_bytes": header_size, "page_size_bytes": page,
        "sections": sections, "scope": "Declared ranges checked against file size. Payloads and signatures are unverified."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(image: &mut [u8], fields: &[(usize, u32)]) {
        for &(offset, value) in fields {
            image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
    }

    #[test]
    fn boot_v4_layout_is_visible_from_chat_and_checks_the_last_range() {
        let project = tempfile::tempdir().unwrap();
        let mut image = vec![0; 12_292];
        image[..8].copy_from_slice(b"ANDROID!");
        put(
            &mut image,
            &[(8, 1), (12, 2), (20, 1584), (40, 4), (1580, 4)],
        );
        let path = project.path().join("boot.img");
        std::fs::write(&path, &image).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/boot.img").unwrap();
        let (ok, report) = crate::flow::run_step(project.path(), &action);
        assert!(ok, "{report}");
        let card = crate::rea::method_view::preview("inspect_binary", &report).unwrap();
        assert!(card.text.contains("boot_signature · 0x3000 · 4 B"));

        image.pop();
        let size = image.len() as u64;
        let error = inspect(&mut std::io::Cursor::new(image), size, false).unwrap_err();
        assert!(error.contains("boot_signature"));
    }

    #[test]
    fn vendor_v4_checks_table_dimensions_and_aligned_ranges() {
        let mut image = vec![0; 16_388];
        put(
            &mut image,
            &[
                (8, 4),
                (12, 4096),
                (24, 12),
                (2096, 2128),
                (2100, 3),
                (2112, 108),
                (2116, 1),
                (2120, 108),
                (2124, 4),
            ],
        );
        let size = image.len() as u64;
        let report = inspect(&mut std::io::Cursor::new(&image), size, true).unwrap();
        assert_eq!(report["sections"][2]["offset"], 12_288);
        assert_eq!(report["sections"][3]["offset"], 16_384);
        put(&mut image, &[(2116, 2)]);
        assert!(
            inspect(&mut std::io::Cursor::new(image), size, true)
                .unwrap_err()
                .contains("table size")
        );
    }
}

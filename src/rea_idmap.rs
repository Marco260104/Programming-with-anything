use serde_json::json;
use std::io::{Read, Seek, SeekFrom};

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    let value = bytes.get(at..at + 4).ok_or("Truncated idmap")?;
    Ok(u32::from_le_bytes(
        value.try_into().map_err(|_| "Invalid integer")?,
    ))
}
fn string(bytes: &[u8], cursor: &mut usize) -> Result<String, String> {
    let size = u32_at(bytes, *cursor)? as usize;
    *cursor += 4;
    if size > 4096 {
        return Err("Idmap header string exceeds limit".into());
    }
    let end = cursor.checked_add(size).ok_or("Idmap string overflow")?;
    let value = std::str::from_utf8(bytes.get(*cursor..end).ok_or("Truncated idmap string")?)
        .map_err(|_| "Invalid idmap UTF-8")?;
    let padded = end
        .checked_add((4 - size % 4) % 4)
        .ok_or("Idmap padding overflow")?;
    if padded > bytes.len() {
        return Err("Truncated idmap padding".into());
    }
    if bytes[end..padded].iter().any(|&b| b != 0) {
        return Err("Invalid idmap padding".into());
    }
    *cursor = padded;
    Ok(value.to_owned())
}

struct Counts {
    inline: usize,
    values: usize,
    configs: usize,
    reverse: usize,
    pool_index: u32,
}

fn tail(bytes: &[u8], counts: Counts) -> Result<serde_json::Value, String> {
    let mut rest = bytes;
    let mut take = |size: usize| -> Result<&[u8], String> {
        let (block, next) = rest
            .split_at_checked(size)
            .ok_or("Truncated idmap section")?;
        rest = next;
        Ok(block)
    };
    let ids = take(counts.inline * 4)?;
    let ranges = take(counts.inline * 8)?;
    let values = take(counts.values * 12)?;
    let mut configs = Vec::new();
    for _ in 0..counts.configs {
        let size = u32_at(take(4)?, 0)? as usize;
        if !(4..=256).contains(&size) || size % 4 != 0 {
            return Err("Invalid idmap configuration length".into());
        }
        configs.push(take(size - 4)?);
    }
    let overlays = take(counts.reverse * 4)?;
    let targets = take(counts.reverse * 4)?;
    let pool_size = u32_at(take(4)?, 0)? as usize;
    let pool = take(pool_size)?;
    let padding = take((4 - pool_size % 4) % 4)?;
    if padding.iter().any(|b| *b != 0) || !rest.is_empty() {
        return Err("Unexpected idmap trailing bytes".into());
    }
    let strings = if pool.is_empty() {
        Vec::new()
    } else {
        if !pool.starts_with(&[1, 0])
            || u32_at(pool, 4)? as usize != pool.len()
            || u32_at(pool, 8)? > 512
        {
            return Err("Invalid or excessive idmap string pool".into());
        }
        super::manifest::pool(pool)?
    };
    let mut inline = Vec::new();
    let mut next = 0;
    for i in 0..counts.inline {
        let id = u32_at(ids, i * 4)?;
        let start = u32_at(ranges, i * 8)? as usize;
        let len = u32_at(ranges, i * 8 + 4)? as usize;
        if start != next || len > counts.values - next {
            return Err("Invalid idmap inline range".into());
        }
        next += len;
        for n in start..next {
            let at = n * 12;
            let config = configs
                .get(u32_at(values, at)? as usize)
                .ok_or("Unknown idmap configuration")?;
            if values[at + 4..at + 7] != [8, 0, 0] {
                return Err("Malformed inline resource".into());
            }
            let kind = values[at + 7];
            let data = u32_at(values, at + 8)?;
            if inline.len() < 64 {
                let hex = config
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                let mut row = json!({"target_id":format!("0x{id:08x}"),"configuration_hex":hex,"type":kind,"data":data});
                if kind == 3 {
                    if let Some(text) = data
                        .checked_sub(counts.pool_index)
                        .and_then(|j| strings.get(j as usize))
                    {
                        row["text"] = json!(text.chars().take(256).collect::<String>());
                        row["text_truncated"] = json!(text.chars().count() > 256);
                    }
                }
                inline.push(row);
            }
        }
    }
    if next != counts.values {
        return Err("Unclaimed inline values".into());
    }
    let mut reverse = Vec::new();
    for i in 0..counts.reverse.min(100) {
        let overlay = u32_at(overlays, i * 4)?;
        let target = u32_at(targets, i * 4)?;
        reverse.push(
            json!({"overlay_id":format!("0x{overlay:08x}"),"target_id":format!("0x{target:08x}")}),
        );
    }
    Ok(
        json!({"inline_values":inline,"reverse_mappings":reverse,"string_count":strings.len(),
        "truncated":counts.values>64 || counts.reverse>100}),
    )
}

pub fn inspect(file: &mut (impl Read + Seek), size: u64, display: &str) -> Result<String, String> {
    if size > 1024 * 1024 {
        return Err("Idmap exceeds the 1 MiB inspection limit".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != size || u32_at(&bytes, 0)? != 0x504d4449 {
        return Err("Invalid or changed idmap file".into());
    }
    let version = u32_at(&bytes, 4)?;
    if version != 10 {
        return Err(format!(
            "Unsupported idmap version {version}; only version 10 is supported"
        ));
    }
    let target_crc = u32_at(&bytes, 8)?;
    let overlay_crc = u32_at(&bytes, 12)?;
    let policies = u32_at(&bytes, 16)?;
    let enforce = u32_at(&bytes, 20)?;
    if enforce > 1 {
        return Err("Invalid idmap enforce flag".into());
    }
    let mut cursor = 24;
    let target_path = string(&bytes, &mut cursor)?;
    let overlay_path = string(&bytes, &mut cursor)?;
    let overlay_name = string(&bytes, &mut cursor)?;
    let debug_info = string(&bytes, &mut cursor)?;
    let mut body = json!({"status":"missing","limitations":"No data header present; this is not a complete idmap."});
    if cursor < bytes.len() {
        let count = u32_at(&bytes, cursor)? as usize;
        let inline_count = u32_at(&bytes, cursor + 4)?;
        let inline_value_count = u32_at(&bytes, cursor + 8)?;
        let config_count = u32_at(&bytes, cursor + 12)?;
        let reverse_count = u32_at(&bytes, cursor + 16)?;
        let pool_index = u32_at(&bytes, cursor + 20)?;
        if count > 65_536
            || inline_count > 65_536
            || inline_value_count > 65_536
            || config_count > 65_536
            || reverse_count > 65_536
        {
            return Err("Idmap entry count exceeds inspection limit".into());
        }
        cursor += 24;
        let overlay_start = cursor
            .checked_add(count.checked_mul(4).ok_or("Idmap count overflow")?)
            .ok_or("Idmap offset overflow")?;
        let mapping_end = overlay_start
            .checked_add(count.checked_mul(4).ok_or("Idmap count overflow")?)
            .ok_or("Idmap offset overflow")?;
        if mapping_end > bytes.len() {
            return Err("Truncated idmap target mappings".into());
        }
        let mut mappings = Vec::new();
        let mut previous = None;
        for index in 0..count {
            let target = u32_at(&bytes, cursor + index * 4)?;
            let overlay = u32_at(&bytes, overlay_start + index * 4)?;
            let key = target & 0x00ff_ffff;
            if previous.is_some_and(|v| key <= v) {
                return Err("Idmap target IDs are not strictly ordered".into());
            }
            previous = Some(key);
            if mappings.len() < 100 {
                mappings.push(json!({"target_id":format!("0x{target:08x}"),"overlay_id":format!("0x{overlay:08x}")}));
            }
        }
        body = tail(
            &bytes[mapping_end..],
            Counts {
                inline: inline_count as usize,
                values: inline_value_count as usize,
                configs: config_count as usize,
                reverse: reverse_count as usize,
                pool_index,
            },
        )?;
        body["status"] = json!("parsed");
        body["target_entry_count"] = json!(count);
        body["target_mappings"] = serde_json::Value::Array(mappings);
        body["inline_entry_count"] = json!(inline_count);
        body["inline_value_count"] = json!(inline_value_count);
        body["configuration_count"] = json!(config_count);
        body["reverse_entry_count"] = json!(reverse_count);
        body["string_pool_index"] = json!(pool_index);
        if count > 100 {
            body["truncated"] = json!(true);
        }
        body["limitations"] = json!(
            "Static declarations only. APK CRCs, enabled state and overlay priority are not verified or applied."
        );
    }
    serde_json::to_string_pretty(&json!({"path":display,"format":"Android idmap","version":version,"target_crc":format!("0x{target_crc:08x}"),"overlay_crc":format!("0x{overlay_crc:08x}"),"fulfilled_policies":format!("0x{policies:08x}"),"enforce_overlayable":enforce != 0,"target_path":target_path,"overlay_path":overlay_path,"overlay_name":overlay_name,"debug_info":debug_info,"body":body})).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_v10_header_and_rejects_unsupported_or_truncated() {
        let mut data = Vec::new();
        for value in [0x504d4449u32, 10, 1, 2, 3, 1] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        for value in ["target.apk", "overlay.apk", "overlay", ""] {
            data.extend_from_slice(&(value.len() as u32).to_le_bytes());
            data.extend_from_slice(value.as_bytes());
            while data.len() % 4 != 0 {
                data.push(0);
            }
        }
        let mut cursor = std::io::Cursor::new(&data);
        let result: serde_json::Value =
            serde_json::from_str(&inspect(&mut cursor, data.len() as u64, "test.idmap").unwrap())
                .unwrap();
        assert_eq!(result["target_path"], "target.apk");
        assert_eq!(result["overlay_name"], "overlay");
        assert_eq!(result["enforce_overlayable"], true);
        assert!(inspect(&mut std::io::Cursor::new(&data[..20]), 20, "bad").is_err());
        data[4..8].copy_from_slice(&9u32.to_le_bytes());
        assert!(inspect(&mut std::io::Cursor::new(&data), data.len() as u64, "old").is_err());
    }
    #[test]
    fn reads_inline_strings_and_reverse_ids_through_chat() {
        let mut data = Vec::new();
        for v in [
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
            0,
            1,
            1,
            1,
            1,
            7,
            0x7f010001,
            0,
            1,
            0,
            0x03000008,
            7,
            8,
            0,
            0x80010002,
            0x7f010001,
            40,
        ] {
            data.extend(v.to_le_bytes());
        }
        data.extend_from_slice(&super::super::resources::sample_table()[12..52]);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.idmap"), &data).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/notes.idmap").unwrap();
        let (ok, output) = crate::flow::run_step(dir.path(), &action);
        assert!(ok, "{output}");
        let result: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["body"]["inline_values"][0]["text"], "Demo");
        assert_eq!(
            result["body"]["reverse_mappings"][0]["overlay_id"],
            "0x80010002"
        );
        let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
        assert!(card.text.contains("Inline · 1") && !card.partial);
        for n in 41..data.len() {
            assert!(inspect(&mut std::io::Cursor::new(&data[..n]), n as u64, "bad").is_err());
        }
        for at in [68, 72, 76, 80, 88, 104] {
            let mut bad = data.clone();
            bad[at] = 255;
            assert!(inspect(&mut std::io::Cursor::new(&bad), bad.len() as u64, "bad").is_err());
        }
    }

    #[test]
    fn reads_parallel_v10_target_arrays_and_rejects_invalid_order() {
        let mut data = Vec::new();
        for value in [0x504d4449u32, 10, 1, 2, 3, 1] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        for _ in 0..4 {
            data.extend_from_slice(&0u32.to_le_bytes());
        }
        for value in [
            2u32, 0, 0, 0, 0, 0, 0x7f010001, 0x7f010002, 0x80020003, 0x80020004, 0,
        ] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        let result: serde_json::Value = serde_json::from_str(
            &inspect(&mut std::io::Cursor::new(&data), data.len() as u64, "map").unwrap(),
        )
        .unwrap();
        assert_eq!(
            result["body"]["target_mappings"][1]["overlay_id"],
            "0x80020004"
        );
        let first_target = 24 + 16 + 24;
        data[first_target + 4..first_target + 8].copy_from_slice(&0x7f010001u32.to_le_bytes());
        assert!(inspect(&mut std::io::Cursor::new(&data), data.len() as u64, "bad").is_err());
        assert!(
            inspect(
                &mut std::io::Cursor::new(&data[..data.len() - 5]),
                (data.len() - 5) as u64,
                "bad"
            )
            .is_err()
        );
    }
}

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
            "Unsupported idmap version {version}; only version 10 headers are supported"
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
    let target_name = string(&bytes, &mut cursor)?;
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
        body = json!({"status":"target mappings read","target_entry_count":count,"target_mappings":mappings,"truncated":count > 100,"inline_entry_count":inline_count,"inline_value_count":inline_value_count,"configuration_count":config_count,"reverse_entry_count":reverse_count,"string_pool_index":pool_index,"limitations":"Only the data header and target mapping arrays are checked; the remaining body, APK CRCs, enabled state and overlay priority are not verified or applied."});
    }
    serde_json::to_string_pretty(&json!({"path":display,"format":"Android idmap","version":version,"target_crc":format!("0x{target_crc:08x}"),"overlay_crc":format!("0x{overlay_crc:08x}"),"fulfilled_policies":format!("0x{policies:08x}"),"enforce_overlayable":enforce != 0,"target_path":target_path,"overlay_path":overlay_path,"target_name":target_name,"debug_info":debug_info,"body":body})).map_err(|e| e.to_string())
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
        assert_eq!(result["target_name"], "overlay");
        assert_eq!(result["enforce_overlayable"], true);
        assert!(inspect(&mut std::io::Cursor::new(&data[..20]), 20, "bad").is_err());
        data[4..8].copy_from_slice(&9u32.to_le_bytes());
        assert!(inspect(&mut std::io::Cursor::new(&data), data.len() as u64, "old").is_err());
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
            2u32, 0, 0, 0, 0, 0, 0x7f010001, 0x7f010002, 0x80020003, 0x80020004,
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
        assert!(inspect(
            &mut std::io::Cursor::new(&data[..data.len() - 5]),
            (data.len() - 5) as u64,
            "bad"
        )
        .is_err());
    }
}

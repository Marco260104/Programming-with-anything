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
    let overlay_name = string(&bytes, &mut cursor)?;
    let debug_info = string(&bytes, &mut cursor)?;
    serde_json::to_string_pretty(&json!({"path":display,"format":"Android idmap","version":version,"target_crc":format!("0x{target_crc:08x}"),"overlay_crc":format!("0x{overlay_crc:08x}"),"fulfilled_policies":format!("0x{policies:08x}"),"enforce_overlayable":enforce != 0,"target_path":target_path,"overlay_path":overlay_path,"overlay_name":overlay_name,"debug_info":debug_info,"limitations":"Header only: mapping data, APK CRCs, enabled state and overlay priority are not verified or applied."})).map_err(|e| e.to_string())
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
        assert_eq!(result["enforce_overlayable"], true);
        assert!(inspect(&mut std::io::Cursor::new(&data[..20]), 20, "bad").is_err());
        data[4..8].copy_from_slice(&9u32.to_le_bytes());
        assert!(inspect(&mut std::io::Cursor::new(&data), data.len() as u64, "old").is_err());
    }
}

use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

fn read_at(file: &mut File, offset: u64, bytes: &mut [u8]) -> Result<(), String> {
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

pub fn dex(file: &mut File, size: u64, display: &str) -> Result<String, String> {
    let mut header = [0u8; 112];
    read_at(file, 0, &mut header)?;
    if !header[4..7].iter().all(u8::is_ascii_digit) || header[7] != 0 {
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
    let mut strings = Vec::<Value>::new();
    let count = le32(&header, 56).min(40);
    let offset = u64::from(le32(&header, 60));
    for index in 0..count {
        let mut pointer = [0u8; 4];
        read_at(file, offset + u64::from(index) * 4, &mut pointer)?;
        let start = u64::from(le32(&pointer, 0));
        if start >= size {
            return Err("Invalid DEX string offset.".into());
        }
        let take = (size - start).min(1024) as usize;
        let mut data = vec![0; take];
        read_at(file, start, &mut data)?;
        let prefix = data.iter().take(5).position(|b| b & 0x80 == 0);
        if let Some(prefix) = prefix {
            let content = &data[prefix + 1..];
            if let Some(end) = content.iter().position(|&b| b == 0) {
                if content[..end].is_ascii() {
                    strings.push(
                        json!({"index":index,"text":String::from_utf8_lossy(&content[..end])}),
                    );
                }
            }
        }
    }
    serde_json::to_string_pretty(&json!({"path":display,"format":"Android DEX","version":String::from_utf8_lossy(&header[4..7]),"size_bytes":size,"tables":tables,"ascii_strings":strings,"limitations":"Header and table bounds plus up to 40 ASCII string entries only; checksums, UTF-8 variants, bytecode and decompilation are not validated."})).map_err(|e| e.to_string())
}

pub fn apk(file: &mut File, size: u64, display: &str) -> Result<String, String> {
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
        return Err("Multi-disk and ZIP64 APKs are not supported.".into());
    }
    if count > 4096
        || central_size > 1024 * 1024
        || u64::from(central_offset) + u64::from(central_size)
            > size - tail_size as u64 + end as u64
    {
        return Err("APK directory exceeds inspection limits or has invalid bounds.".into());
    }
    let mut directory = vec![0; central_size as usize];
    read_at(file, u64::from(central_offset), &mut directory)?;
    let mut cursor = 0usize;
    let mut entries = Vec::new();
    let mut dex_count = 0usize;
    let mut manifest = false;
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
        manifest |= name == "AndroidManifest.xml";
        if name.starts_with("classes") && name.ends_with(".dex") && !name.contains('/') {
            dex_count += 1;
        }
        if entries.len() < 40 {
            entries.push(json!({"name":name.chars().take(256).collect::<String>(),"compressed_bytes":le32(&directory,cursor+20),"uncompressed_bytes":le32(&directory,cursor+24),"method":le16(&directory,cursor+10)}));
        }
        cursor = next;
    }
    if cursor != directory.len() {
        return Err("Unexpected data in ZIP central directory.".into());
    }
    serde_json::to_string_pretty(&json!({"path":display,"format":"APK (ZIP directory)","entry_count":count,"manifest_present":manifest,"dex_entry_count":dex_count,"entries":entries,"truncated":count > 40,"limitations":"Lists central-directory metadata only; entries are not extracted, signatures and manifest contents are not verified, and DEX is not decompiled."})).map_err(|e| e.to_string())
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
    serde_json::to_string_pretty(&json!({"path":display,"format":"U-Boot legacy uImage","name":String::from_utf8_lossy(&header[32..32+name_end]),"payload_size_bytes":payload,"load_address":be32(&header,16),"entry_address":be32(&header,20),"os_id":header[28],"architecture_id":header[29],"type_id":header[30],"compression_id":header[31],"limitations":"Header only; CRCs and payload contents are not verified or extracted."})).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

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

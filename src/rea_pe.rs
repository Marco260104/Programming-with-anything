use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

fn read_at(file: &mut (impl Read + Seek), size: u64, offset: u64, buf: &mut [u8]) -> Result<(), String> {
    if offset.checked_add(buf.len() as u64).is_none_or(|end| end > size) {
        return Err("PE header exceeds file bounds".into());
    }
    file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    file.read_exact(buf).map_err(|e| e.to_string())
}

fn u16le(b: &[u8], at: usize) -> u16 { u16::from_le_bytes([b[at], b[at + 1]]) }
fn u32le(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }

pub fn inspect(file: &mut (impl Read + Seek), size: u64, offset: u64, coff: &[u8; 24]) -> Result<Value, String> {
    let count = u16le(coff, 6);
    let optional_size = u16le(coff, 20) as u64;
    let optional_offset = offset.checked_add(24).ok_or("PE offset overflow")?;
    let section_offset = optional_offset.checked_add(optional_size).ok_or("PE offset overflow")?;
    if section_offset.checked_add(u64::from(count) * 40).is_none_or(|end| end > size) {
        return Err("PE section table exceeds file bounds".into());
    }
    let mut optional = [0u8; 32];
    let mut result = json!({"section_count":count,"section_list_truncated":count > 96,
        "limitations":"Static headers only; imports, exports, signatures and code semantics are not validated."});
    let mut entry = None;
    if optional_size >= 32 {
        read_at(file, size, optional_offset, &mut optional)?;
        match u16le(&optional, 0) {
            0x10b | 0x20b => {
                let is_64 = u16le(&optional, 0) == 0x20b;
                entry = Some(u32le(&optional, 16));
                result["optional_header"] = json!({"format":if is_64 { "PE32+" } else { "PE32" },
                    "entry_point_rva":entry,
                    "image_base":if is_64 { u64::from_le_bytes(optional[24..32].try_into().unwrap()) } else { u64::from(u32le(&optional, 28)) }});
            }
            value => result["optional_header_error"] = json!(format!("Unsupported PE optional header magic 0x{value:04x}")),
        }
    } else if optional_size != 0 {
        result["optional_header_error"] = json!("PE optional header is too short");
    }
    let mut sections = Vec::new();
    let mut entry_matches = Vec::new();
    for index in 0..count.min(96) {
        let mut section = [0u8; 40];
        read_at(file, size, section_offset + u64::from(index) * 40, &mut section)?;
        let name_end = section[..8].iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&section[..name_end]).into_owned();
        let virtual_size = u32le(&section, 8);
        let rva = u32le(&section, 12);
        let raw_size = u32le(&section, 16);
        let raw_offset = u32le(&section, 20);
        let flags = u32le(&section, 36);
        if entry.is_some_and(|e| e != 0 && u64::from(e) >= u64::from(rva) && u64::from(e) < u64::from(rva) + u64::from(virtual_size.max(raw_size))) {
            entry_matches.push(index);
        }
        sections.push(json!({"index":index,"name":name,"virtual_address":rva,"virtual_size":virtual_size,
            "file_offset":raw_offset,"file_size":raw_size,
            "file_range_valid":raw_size == 0 || u64::from(raw_offset) + u64::from(raw_size) <= size,
            "characteristics":format!("0x{flags:08x}"),"readable":flags & 0x40000000 != 0,
            "writable":flags & 0x80000000 != 0,"executable":flags & 0x20000000 != 0}));
    }
    result["sections"] = json!(sections);
    if count <= 96 && entry_matches.len() == 1 { result["entry_section_index"] = json!(entry_matches[0]); }
    if entry_matches.len() > 1 { result["entry_section_error"] = json!("Entry point overlaps multiple sections"); }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_sections_and_entry_point_without_loading_section_contents() {
        let mut data = vec![0u8; 512];
        data[64..68].copy_from_slice(b"PE\0\0");
        data[70..72].copy_from_slice(&1u16.to_le_bytes());
        data[84..86].copy_from_slice(&32u16.to_le_bytes());
        data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        data[104..108].copy_from_slice(&0x1010u32.to_le_bytes());
        data[112..120].copy_from_slice(&0x140000000u64.to_le_bytes());
        data[120..125].copy_from_slice(b".text");
        data[128..132].copy_from_slice(&0x80u32.to_le_bytes());
        data[132..136].copy_from_slice(&0x1000u32.to_le_bytes());
        data[136..140].copy_from_slice(&0x100u32.to_le_bytes());
        data[140..144].copy_from_slice(&256u32.to_le_bytes());
        data[156..160].copy_from_slice(&0x60000020u32.to_le_bytes());
        let coff: [u8; 24] = data[64..88].try_into().unwrap();
        let result = inspect(&mut Cursor::new(&data), data.len() as u64, 64, &coff).unwrap();
        assert_eq!(result["optional_header"]["entry_point_rva"], 0x1010);
        assert_eq!(result["optional_header"]["image_base"], 0x140000000u64);
        assert_eq!(result["entry_section_index"], 0);
        assert_eq!(result["sections"][0]["name"], ".text");
        assert_eq!(result["sections"][0]["executable"], true);
        assert_eq!(result["sections"][0]["file_range_valid"], true);
        assert!(inspect(&mut Cursor::new(&data), 130, 64, &coff).is_err());
        data[140..144].copy_from_slice(&500u32.to_le_bytes());
        let result = inspect(&mut Cursor::new(&data), data.len() as u64, 64, &coff).unwrap();
        assert_eq!(result["sections"][0]["file_range_valid"], false);
    }
}

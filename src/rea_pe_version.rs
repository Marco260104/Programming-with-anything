use super::{Section, read_rva, u16le, u32le};
use serde_json::{Value, json};
use std::io::{Read, Seek};

pub(super) fn inspect(
    file: &mut (impl Read + Seek),
    size: u64,
    sections: &[Section],
    base: u32,
    length: u32,
) -> Result<Option<Value>, String> {
    let mut read = |offset: u32, bytes: &mut [u8]| {
        if u64::from(offset) + bytes.len() as u64 > u64::from(length) {
            return Err("Resource exceeds its directory".to_owned());
        }
        read_rva(
            file,
            size,
            sections,
            base.checked_add(offset).ok_or("Invalid resource offset")?,
            bytes,
        )
    };
    let mut offset = 0;
    for depth in 0..3 {
        let mut header = [0; 16];
        read(offset, &mut header)?;
        let count = usize::from(u16le(&header, 12)) + usize::from(u16le(&header, 14));
        if count > 1024 {
            return Err("Resource directory limit exceeded".into());
        }
        let mut entries = vec![0; count * 8];
        read(
            offset.checked_add(16).ok_or("Invalid resource table")?,
            &mut entries,
        )?;
        let Some(entry) = entries
            .chunks_exact(8)
            .find(|e| depth != 0 || u32le(e, 0) == 16)
        else {
            return Ok(None);
        };
        let child = u32le(entry, 4);
        if (child >> 31 == 1) != (depth < 2) {
            return Err("Invalid version resource tree".into());
        }
        offset = child & 0x7fff_ffff;
    }
    let mut data = [0; 16];
    read(offset, &mut data)?;
    let len = u32le(&data, 4);
    if !(6..=65535).contains(&len) {
        return Err("Invalid version resource size".into());
    }
    let mut bytes = vec![0; len as usize];
    read_rva(file, size, sections, u32le(&data, 0), &mut bytes)?;
    parse(&bytes)
        .map(Some)
        .ok_or_else(|| "Invalid VERSIONINFO".into())
}

fn wide(bytes: &[u8]) -> Option<String> {
    let words = bytes
        .chunks_exact(2)
        .map(|p| u16le(p, 0))
        .take_while(|v| *v != 0);
    char::decode_utf16(words)
        .collect::<Result<String, _>>()
        .ok()
}

fn block(bytes: &[u8]) -> Option<(String, &[u8], &[u8])> {
    let header = bytes.get(..6)?;
    let record = bytes.get(..usize::from(u16le(header, 0)))?;
    let key = record.get(6..)?;
    let end = key.chunks_exact(2).take(96).position(|p| p == [0, 0])? * 2;
    let start = (8 + end).next_multiple_of(4);
    let len = usize::from(u16le(header, 2)) * if u16le(header, 4) == 1 { 2 } else { 1 };
    let value = record.get(start..start + len)?;
    let rest = record
        .get((start + len).next_multiple_of(4)..)
        .unwrap_or_default();
    Some((wide(&key[..end])?, value, rest))
}

fn children(mut data: &[u8]) -> impl Iterator<Item = (String, &[u8], &[u8])> {
    std::iter::from_fn(move || {
        let child = block(data)?;
        let next = usize::from(u16le(data, 0)).next_multiple_of(4);
        data = data.get(next..).unwrap_or_default();
        Some(child)
    })
    .take(128)
}

fn parse(bytes: &[u8]) -> Option<Value> {
    let (key, fixed, groups) = block(bytes)?;
    if key != "VS_VERSION_INFO" || fixed.len() < 52 || u32le(fixed, 0) != 0xfeef04bd {
        return None;
    }
    let version = |i| {
        format!(
            "{}.{}.{}.{}",
            u16le(fixed, i + 2),
            u16le(fixed, i),
            u16le(fixed, i + 6),
            u16le(fixed, i + 4)
        )
    };
    let mut info = json!({"file_version":version(8),"product_version":version(16)});
    let Some((_, _, tables)) = children(groups).find(|(k, _, _)| k == "StringFileInfo") else {
        return Some(info);
    };
    if let Some((locale, _, strings)) = children(tables).next() {
        if locale.len() == 8 && locale.bytes().all(|c| c.is_ascii_hexdigit()) {
            info["language_codepage"] = json!(locale);
            for (key, data, _) in children(strings) {
                if matches!(
                    key.as_str(),
                    "ProductName"
                        | "FileDescription"
                        | "CompanyName"
                        | "OriginalFilename"
                        | "ProductVersion"
                        | "FileVersion"
                ) && data.len() <= 512
                    && data.len() % 2 == 0
                {
                    if let Some(s) = wide(data)
                        .filter(|v| !v.trim().is_empty() && !v.chars().any(char::is_control))
                    {
                        info[key] = json!(s);
                    }
                }
            }
        }
    }
    Some(info)
}

#[test]
fn rejects_truncated_records_and_reads_fixed_versions() {
    let mut b = vec![0u8; 92];
    b[0] = 92;
    b[2] = 52;
    for (i, c) in b"VS_VERSION_INFO".iter().enumerate() {
        b[6 + i * 2] = *c;
    }
    b[40..44].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
    b[48..56].copy_from_slice(&[2, 0, 1, 0, 4, 0, 3, 0]);
    for n in 0..92 {
        assert!(parse(&b[..n]).is_none());
    }
    assert_eq!(parse(&b).unwrap()["file_version"], "1.2.3.4");
}

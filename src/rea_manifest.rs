use serde_json::{Value, json};

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2)
            .ok_or("Truncated binary XML")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        b.get(at..at + 4)
            .ok_or("Truncated binary XML")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn len8(b: &[u8], pos: &mut usize) -> Result<usize, String> {
    let first = *b.get(*pos).ok_or("Truncated string length")?;
    *pos += 1;
    if first & 0x80 == 0 {
        Ok(first as usize)
    } else {
        let second = *b.get(*pos).ok_or("Truncated string length")?;
        *pos += 1;
        Ok(((first as usize & 0x7f) << 8) | second as usize)
    }
}
fn len16(b: &[u8], pos: &mut usize) -> Result<usize, String> {
    let first = u16_at(b, *pos)?;
    *pos += 2;
    if first & 0x8000 == 0 {
        Ok(first as usize)
    } else {
        let second = u16_at(b, *pos)?;
        *pos += 2;
        Ok(((first as usize & 0x7fff) << 16) | second as usize)
    }
}
pub(super) fn pool(chunk: &[u8]) -> Result<Vec<String>, String> {
    let header = u16_at(chunk, 2)? as usize;
    let count = u32_at(chunk, 8)? as usize;
    let flags = u32_at(chunk, 16)?;
    let start = u32_at(chunk, 20)? as usize;
    if header < 28
        || count > 8192
        || header
            .checked_add(count * 4)
            .is_none_or(|n| n > chunk.len())
        || start > chunk.len()
    {
        return Err("Invalid binary XML string pool".into());
    }
    let mut strings = Vec::with_capacity(count);
    for i in 0..count {
        let mut at = start
            .checked_add(u32_at(chunk, header + i * 4)? as usize)
            .ok_or("String offset overflow")?;
        let value = if flags & 0x100 != 0 {
            let _units = len8(chunk, &mut at)?;
            let length = len8(chunk, &mut at)?;
            if length > 4096 {
                return Err("Binary XML string exceeds limit".into());
            }
            let bytes = chunk.get(at..at + length).ok_or("Truncated UTF-8 string")?;
            if chunk.get(at + length) != Some(&0) {
                return Err("Unterminated UTF-8 string".into());
            }
            std::str::from_utf8(bytes)
                .map_err(|_| "Invalid UTF-8 string")?
                .to_owned()
        } else {
            let length = len16(chunk, &mut at)?;
            if length > 4096 {
                return Err("Binary XML string exceeds limit".into());
            }
            let mut chars = Vec::with_capacity(length);
            for i in 0..length {
                chars.push(u16_at(chunk, at + i * 2)?);
            }
            if u16_at(chunk, at + length * 2)? != 0 {
                return Err("Unterminated UTF-16 string".into());
            }
            String::from_utf16(&chars).map_err(|_| "Invalid UTF-16 string")?
        };
        strings.push(value);
    }
    Ok(strings)
}
fn string(strings: &[String], index: u32) -> Result<&str, String> {
    strings
        .get(index as usize)
        .map(String::as_str)
        .ok_or_else(|| "Binary XML string index is out of bounds".into())
}

pub fn parse(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() < 8
        || u16_at(bytes, 0)? != 3
        || u16_at(bytes, 2)? != 8
        || u32_at(bytes, 4)? as usize != bytes.len()
    {
        return Err("Expected Android binary XML".into());
    }
    let mut strings = None;
    let mut elements = Vec::new();
    let mut seen = 0usize;
    let mut pos = 8usize;
    while pos < bytes.len() {
        let kind = u16_at(bytes, pos)?;
        let header = u16_at(bytes, pos + 2)? as usize;
        let size = u32_at(bytes, pos + 4)? as usize;
        if header < 8 || size < header || pos.checked_add(size).is_none_or(|n| n > bytes.len()) {
            return Err("Invalid binary XML chunk bounds".into());
        }
        let chunk = &bytes[pos..pos + size];
        if kind == 1 {
            if strings.is_some() {
                return Err("Duplicate string pool".into());
            }
            strings = Some(pool(chunk)?);
        }
        if kind == 0x102 {
            if header < 16 || size < 36 {
                return Err("Invalid XML element chunk".into());
            }
            let names = strings.as_ref().ok_or("Element before string pool")?;
            let name = string(names, u32_at(chunk, 20)?)?;
            let attr_start = u16_at(chunk, 24)? as usize;
            let attr_size = u16_at(chunk, 26)? as usize;
            let attr_count = u16_at(chunk, 28)? as usize;
            if attr_start < 20
                || attr_size < 20
                || attr_count > 256
                || 16usize
                    .checked_add(attr_start)
                    .and_then(|n| n.checked_add(attr_count * attr_size))
                    .is_none_or(|n| n > size)
            {
                return Err("Invalid XML attributes".into());
            }
            let mut attrs = serde_json::Map::new();
            let mut references = Vec::new();
            for i in 0..attr_count {
                let at = 16 + attr_start + i * attr_size;
                let key = string(names, u32_at(chunk, at + 4)?)?;
                let raw = u32_at(chunk, at + 8)?;
                let kind = *chunk.get(at + 15).ok_or("Truncated XML value")?;
                let data = u32_at(chunk, at + 16)?;
                if kind == 1 {
                    references.push(json!({"attribute":key,"id":format!("0x{data:08x}")}));
                }
                let value = if kind == 1 {
                    json!(format!("@0x{data:08x}"))
                } else if raw != u32::MAX {
                    json!(string(names, raw)?)
                } else {
                    match kind {
                        3 => json!(string(names, data)?),
                        0x10 => json!(data as i32),
                        0x11 => json!(format!("0x{data:08x}")),
                        0x12 => json!(data != 0),
                        1 => json!(format!("@0x{data:08x}")),
                        _ => json!({"type":kind,"data":data}),
                    }
                };
                attrs.insert(key.to_owned(), value);
            }
            seen += 1;
            if elements.len() < 100 {
                elements.push(
                    json!({"element":name,"attributes":attrs,"resource_references":references}),
                );
            }
        }
        pos += size;
    }
    if strings.is_none() {
        return Err("Missing binary XML string pool".into());
    }
    Ok(
        json!({"format":"Android binary XML","elements":elements,"element_count":seen,"truncated":seen > 100,"limitations":"Static attributes only; resource resolution is reported separately and APK authenticity is not verified."}),
    )
}

#[cfg(test)]
pub(crate) fn sample_manifest() -> Vec<u8> {
    sample_xml(false)
}

#[cfg(test)]
pub(crate) fn sample_xml(overlay: bool) -> Vec<u8> {
    let mut strings = vec!["manifest", "package", "org.example"];
    if overlay {
        strings.extend(["overlay", "targetPackage", "org.notes"]);
    }
    let mut pool_data = Vec::new();
    let mut offsets = Vec::new();
    for value in strings {
        offsets.push(pool_data.len() as u32);
        pool_data.push(value.len() as u8);
        pool_data.push(value.len() as u8);
        pool_data.extend_from_slice(value.as_bytes());
        pool_data.push(0);
    }
    while pool_data.len() % 4 != 0 {
        pool_data.push(0);
    }
    let pool_size = 28 + 4 * offsets.len() + pool_data.len();
    let mut pool = vec![0u8; 28];
    pool[0..2].copy_from_slice(&1u16.to_le_bytes());
    pool[2..4].copy_from_slice(&28u16.to_le_bytes());
    pool[4..8].copy_from_slice(&(pool_size as u32).to_le_bytes());
    pool[8..12].copy_from_slice(&(offsets.len() as u32).to_le_bytes());
    pool[16..20].copy_from_slice(&0x100u32.to_le_bytes());
    pool[20..24].copy_from_slice(&(28u32 + 4 * offsets.len() as u32).to_le_bytes());
    for offset in offsets {
        pool.extend_from_slice(&offset.to_le_bytes());
    }
    pool.extend(pool_data);
    let mut element = vec![0u8; 56];
    element[0..2].copy_from_slice(&0x102u16.to_le_bytes());
    element[2..4].copy_from_slice(&16u16.to_le_bytes());
    element[4..8].copy_from_slice(&56u32.to_le_bytes());
    element[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    element[20..24].copy_from_slice(&0u32.to_le_bytes());
    element[24..26].copy_from_slice(&20u16.to_le_bytes());
    element[26..28].copy_from_slice(&20u16.to_le_bytes());
    element[28..30].copy_from_slice(&1u16.to_le_bytes());
    element[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
    element[40..44].copy_from_slice(&1u32.to_le_bytes());
    element[44..48].copy_from_slice(&2u32.to_le_bytes());
    element[48..50].copy_from_slice(&8u16.to_le_bytes());
    element[51] = 3;
    element[52..56].copy_from_slice(&2u32.to_le_bytes());
    if overlay {
        let mut child = element.clone();
        for (at, index) in [(20, 3u32), (40, 4), (44, 5), (52, 5)] {
            child[at..at + 4].copy_from_slice(&index.to_le_bytes());
        }
        element.extend(child);
    }
    let mut xml = vec![3, 0, 8, 0];
    xml.extend_from_slice(&((8 + pool.len() + element.len()) as u32).to_le_bytes());
    xml.extend(pool);
    xml.extend(element);
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_manifest_attributes_and_rejects_truncation() {
        let sample = sample_manifest();
        let result = parse(&sample).unwrap();
        assert_eq!(result["elements"][0]["element"], "manifest");
        assert_eq!(
            result["elements"][0]["attributes"]["package"],
            "org.example"
        );
        assert!(parse(&sample[..sample.len() - 1]).is_err());
        let mut bad = sample;
        let n = bad.len();
        bad[n - 16..n - 12].copy_from_slice(&99u32.to_le_bytes());
        assert!(parse(&bad).is_err());
    }
}

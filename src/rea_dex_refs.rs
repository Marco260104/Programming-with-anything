use serde_json::{json, Value};

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2)
            .ok_or("Truncated DEX reference")?
            .try_into()
            .map_err(|_| "Invalid DEX integer")?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        b.get(at..at + 4)
            .ok_or("Truncated DEX reference")?
            .try_into()
            .map_err(|_| "Invalid DEX integer")?,
    ))
}
pub(super) fn text(bytes: &[u8], header: &[u8], index: u32) -> Result<String, String> {
    if index >= u32_at(header, 56)? {
        return Err("String index out of bounds".into());
    }
    let at = u32_at(header, 60)? as usize + index as usize * 4;
    let pos = u32_at(bytes, at)? as usize;
    decode_string(bytes.get(pos..).ok_or("Invalid string offset")?)
}

pub(super) fn decode_string(bytes: &[u8]) -> Result<String, String> {
    let mut pos = 0usize;
    let mut length = 0u32;
    let mut terminated = false;
    for i in 0..5 {
        let byte = *bytes.get(pos).ok_or("Truncated string length")?;
        pos += 1;
        if i == 4 && byte & 0xf0 != 0 {
            return Err("Invalid string length".into());
        }
        length |= u32::from(byte & 0x7f) << (i * 7);
        if byte & 0x80 == 0 {
            terminated = true;
            break;
        }
    }
    if !terminated {
        return Err("Invalid string length".into());
    }
    if length > 512 { return Err("String exceeds inspection limit".into()); }
    let mut units = Vec::with_capacity(length as usize);
    let start = pos;
    loop {
        let first = *bytes.get(pos).ok_or("Unterminated DEX string")?;
        pos += 1;
        if first == 0 { break; }
        if pos - start > 1536 { return Err("String exceeds inspection limit".into()); }
        let continuation = |at: usize| -> Result<u8, String> {
            let byte = *bytes.get(at).ok_or("Truncated DEX string")?;
            if byte & 0xc0 != 0x80 { return Err("Invalid DEX MUTF-8 continuation".into()); }
            Ok(byte & 0x3f)
        };
        let unit = match first {
            0x01..=0x7f => u16::from(first),
            0xc0..=0xdf => {
                let value = (u16::from(first & 0x1f) << 6) | u16::from(continuation(pos)?);
                pos += 1;
                if value < 0x80 && !(first == 0xc0 && value == 0) { return Err("Overlong DEX MUTF-8 sequence".into()); }
                value
            }
            0xe0..=0xef => {
                let value = (u16::from(first & 0x0f) << 12) | (u16::from(continuation(pos)?) << 6) | u16::from(continuation(pos + 1)?);
                pos += 2;
                if value < 0x800 { return Err("Overlong DEX MUTF-8 sequence".into()); }
                value
            }
            _ => return Err("Invalid DEX MUTF-8 sequence".into()),
        };
        units.push(unit);
        if units.len() > length as usize { return Err("DEX string length mismatch".into()); }
    }
    if units.len() != length as usize { return Err("DEX string length mismatch".into()); }
    String::from_utf16(&units).map_err(|_| "DEX string has unpaired UTF-16 surrogates".into())
}
fn class_name(bytes: &[u8], header: &[u8], index: u16) -> Result<String, String> {
    if u32::from(index) >= u32_at(header, 64)? {
        return Err("Type index out of bounds".into());
    }
    let at = u32_at(header, 68)? as usize + usize::from(index) * 4;
    text(bytes, header, u32_at(bytes, at)?)
}
pub fn resolve(bytes: &[u8], header: &[u8], kind: &str, index: u32) -> Result<Value, String> {
    match kind {
        "string" => Ok(json!({"text":text(bytes, header, index)?})),
        "method" | "field" => {
            let (count_at, offset_at) = if kind == "method" { (88, 92) } else { (80, 84) };
            if index >= u32_at(header, count_at)? {
                return Err(format!("{kind} index out of bounds"));
            }
            let at = u32_at(header, offset_at)? as usize + index as usize * 8;
            let owner = class_name(bytes, header, u16_at(bytes, at)?)?;
            let name = text(bytes, header, u32_at(bytes, at + 4)?)?;
            Ok(json!({"class":owner,"name":name}))
        }
        _ => Err("Unsupported reference kind".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_string(encoded: &[u8]) -> Result<String, String> {
        let mut data = vec![0u8; 116];
        data[56..60].copy_from_slice(&1u32.to_le_bytes());
        data[60..64].copy_from_slice(&112u32.to_le_bytes());
        data[112..116].copy_from_slice(&116u32.to_le_bytes());
        data.extend_from_slice(encoded);
        text(&data, &data[..112], 0)
    }

    #[test]
    fn resolves_modified_utf8_and_validates_lengths() {
        assert_eq!(read_string(b"\x04caf\xc3\xa9\0").unwrap(), "café");
        assert_eq!(read_string(b"\x03A\xc0\x80B\0").unwrap(), "A\0B");
        assert_eq!(read_string(b"\x02\xed\xa0\xbd\xed\xb8\x80\0").unwrap(), "😀");
        assert!(read_string(b"\x01\xed\xa0\xbd\0").unwrap_err().contains("surrogates"));
        assert!(read_string(b"\x02A\0").unwrap_err().contains("length"));
        assert!(read_string(b"\x01\xc1\x81\0").is_err());
        assert!(read_string(b"\x01\xf0\x9f\x98\x80\0").is_err());
        assert!(read_string(b"\x01\xc3\0").is_err());
        assert!(read_string(b"\x01A").is_err());
    }
}

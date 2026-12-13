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
pub(super) fn type_name(bytes: &[u8], header: &[u8], index: u32) -> Result<String, String> {
    if index >= u32_at(header, 64)? {
        return Err("Type index out of bounds".into());
    }
    let base = u32_at(header, 68)? as usize;
    let at = (index as usize).checked_mul(4).and_then(|n| base.checked_add(n)).ok_or("Type offset overflow")?;
    text(bytes, header, u32_at(bytes, at)?)
}

fn prototype(bytes: &[u8], header: &[u8], index: u16) -> Result<Value, String> {
    if u32::from(index) >= u32_at(header, 72)? { return Err("Prototype index out of bounds".into()); }
    let at = (u32_at(header, 76)? as usize).checked_add(usize::from(index) * 12).ok_or("Prototype offset overflow")?;
    let returns = type_name(bytes, header, u32_at(bytes, at + 4)?)?;
    let offset = u32_at(bytes, at + 8)? as usize;
    let mut parameters = Vec::new();
    if offset != 0 {
        let count = u32_at(bytes, offset)?;
        if count > 64 { return Err("Prototype parameter count exceeds inspection limit".into()); }
        for n in 0..count {
            let entry = offset.checked_add(4).and_then(|p| p.checked_add(n as usize * 2)).ok_or("Parameter offset overflow")?;
            parameters.push(type_name(bytes, header, u32::from(u16_at(bytes, entry)?))?);
        }
    }
    Ok(json!({"parameters":parameters,"return_type":returns}))
}
pub fn resolve(bytes: &[u8], header: &[u8], kind: &str, index: u32) -> Result<Value, String> {
    match kind {
        "string" => Ok(json!({"text":text(bytes, header, index)?})),
        "type" => Ok(json!({"descriptor":type_name(bytes, header, index)?})),
        "method" | "field" => {
            let (count_at, offset_at) = if kind == "method" { (88, 92) } else { (80, 84) };
            if index >= u32_at(header, count_at)? {
                return Err(format!("{kind} index out of bounds"));
            }
            let at = u32_at(header, offset_at)? as usize + index as usize * 8;
            let owner = type_name(bytes, header, u32::from(u16_at(bytes, at)?))?;
            let name = text(bytes, header, u32_at(bytes, at + 4)?)?;
            let mut result = json!({"class":owner,"name":name});
            let detail = u16_at(bytes, at + 2)?;
            if kind == "method" {
                match prototype(bytes, header, detail) {
                    Ok(value) => result["prototype"] = value,
                    Err(error) => result["prototype_error"] = json!(error),
                }
            } else {
                match type_name(bytes, header, u32::from(detail)) {
                    Ok(value) => result["type"] = json!(value),
                    Err(error) => result["type_error"] = json!(error),
                }
            }
            Ok(result)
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

    #[test]
    fn resolves_method_prototypes_and_field_types() {
        let mut bytes = vec![0u8; 320];
        for (at, value) in [
            (56, 4u32), (60, 112), (64, 3), (68, 128), (72, 1), (76, 140),
            (80, 1), (84, 152), (88, 1), (92, 160),
            (112, 200), (116, 215), (120, 220), (124, 225),
            (128, 0), (132, 1), (136, 2), (144, 2), (148, 176),
            (156, 3), (164, 3), (176, 2),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[154..156].copy_from_slice(&1u16.to_le_bytes());
        bytes[180..182].copy_from_slice(&1u16.to_le_bytes());
        bytes[182..184].copy_from_slice(&0u16.to_le_bytes());
        bytes[200..211].copy_from_slice(b"\x09LExample;\0");
        bytes[215..218].copy_from_slice(b"\x01I\0");
        bytes[220..223].copy_from_slice(b"\x01V\0");
        bytes[225..232].copy_from_slice(b"\x05store\0");
        let header = bytes[..112].to_vec();
        let method = resolve(&bytes, &header, "method", 0).unwrap();
        assert_eq!(method["class"], "LExample;");
        assert_eq!(method["name"], "store");
        assert_eq!(method["prototype"]["parameters"], json!(["I", "LExample;"]));
        assert_eq!(method["prototype"]["return_type"], "V");
        assert_eq!(resolve(&bytes, &header, "field", 0).unwrap()["type"], "I");
        bytes[176..180].copy_from_slice(&65u32.to_le_bytes());
        let bounded = resolve(&bytes, &header, "method", 0).unwrap();
        assert!(bounded["prototype_error"].as_str().unwrap().contains("limit"));
        bytes[176..180].copy_from_slice(&1u32.to_le_bytes());
        bytes[180..182].copy_from_slice(&99u16.to_le_bytes());
        assert!(resolve(&bytes, &header, "method", 0).unwrap()["prototype_error"].as_str().unwrap().contains("bounds"));
    }
}

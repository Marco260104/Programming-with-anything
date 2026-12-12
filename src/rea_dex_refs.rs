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
fn text(bytes: &[u8], header: &[u8], index: u32) -> Result<String, String> {
    if index >= u32_at(header, 56)? {
        return Err("String index out of bounds".into());
    }
    let at = u32_at(header, 60)? as usize + index as usize * 4;
    let mut pos = u32_at(bytes, at)? as usize;
    let mut terminated = false;
    for i in 0..5 {
        let byte = *bytes.get(pos).ok_or("Truncated string length")?;
        pos += 1;
        if i == 4 && byte & 0xf0 != 0 {
            return Err("Invalid string length".into());
        }
        if byte & 0x80 == 0 {
            terminated = true;
            break;
        }
    }
    if !terminated {
        return Err("Invalid string length".into());
    }
    let data = bytes.get(pos..).ok_or("Invalid string offset")?;
    let end = data
        .iter()
        .take(512)
        .position(|&b| b == 0)
        .ok_or("String exceeds inspection limit")?;
    if !data[..end].is_ascii() {
        return Err("Non-ASCII DEX strings are not resolved".into());
    }
    Ok(String::from_utf8_lossy(&data[..end]).into_owned())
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

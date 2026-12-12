use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2)
            .ok_or("Truncated DEX")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        b.get(at..at + 4)
            .ok_or("Truncated DEX")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn uleb(b: &[u8], p: &mut usize) -> Result<u32, String> {
    let mut value = 0u32;
    for i in 0..5 {
        let byte = *b.get(*p).ok_or("Truncated DEX LEB128")?;
        *p += 1;
        if i == 4 && byte & 0xf0 != 0 {
            return Err("Invalid DEX LEB128".into());
        }
        value |= u32::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("Invalid DEX LEB128".into())
}
fn method_name(b: &[u8], header: &[u8], index: u32) -> Result<String, String> {
    let methods = u32_at(header, 88)?;
    if index >= methods {
        return Err("DEX method index out of bounds".into());
    }
    let at = u32_at(header, 92)? as usize + index as usize * 8;
    let name_index = u32_at(b, at + 4)?;
    if name_index >= u32_at(header, 56)? {
        return Err("DEX name index out of bounds".into());
    }
    let ptr = u32_at(header, 60)? as usize + name_index as usize * 4;
    let mut offset = u32_at(b, ptr)? as usize;
    let _utf16_length = uleb(b, &mut offset)?;
    let text = b.get(offset..).ok_or("Invalid DEX string offset")?;
    let end = text
        .iter()
        .take(512)
        .position(|&x| x == 0)
        .ok_or("DEX method name too long or unterminated")?;
    Ok(String::from_utf8_lossy(&text[..end]).into_owned())
}

fn instructions(bytes: &[u8], offset: usize) -> Result<Value, String> {
    let registers = u16_at(bytes, offset)?;
    let tries = u16_at(bytes, offset + 6)?;
    let count = u32_at(bytes, offset + 12)? as usize;
    let start = offset.checked_add(16).ok_or("DEX code overflow")?;
    let end = start
        .checked_add(count.checked_mul(2).ok_or("DEX code overflow")?)
        .ok_or("DEX code overflow")?;
    if end > bytes.len() {
        return Err("DEX instructions exceed file".into());
    }
    let mut pc = 0usize;
    let mut decoded = Vec::new();
    let mut pseudocode = Vec::new();
    let mut complete = tries == 0;
    while pc < count && decoded.len() < 64 {
        let word = u16_at(bytes, start + pc * 2)?;
        let op = word as u8;
        let a = (word >> 8) as u8;
        if (matches!(op, 0x0f | 0x11 | 0x13 | 0x14 | 0x15 | 0x90..=0x92)
            && u16::from(a) >= registers)
            || (matches!(op, 0x12 | 0x01 | 0xb0..=0xb2) && u16::from(a & 0xf) >= registers)
            || (matches!(op, 0x01 | 0xb0..=0xb2) && u16::from(a >> 4) >= registers)
            || (matches!(op, 0x0e | 0x0f | 0x11) && pc + 1 != count)
            || (op == 0x0e && a != 0)
        {
            complete = false;
        }
        let (width, text, pseudo) = match op {
            0x00 if word == 0 => (1, "nop".to_owned(), None),
            0x0e => (1, "return-void".to_owned(), Some("return;".to_owned())),
            0x0f => (1, format!("return v{a}"), Some(format!("return v{a};"))),
            0x11 => (
                1,
                format!("return-object v{a}"),
                Some(format!("return v{a};")),
            ),
            0x12 => {
                let reg = a & 0xf;
                let literal = ((a as i8) >> 4) as i32;
                (
                    1,
                    format!("const/4 v{reg}, {literal}"),
                    Some(format!("v{reg} = {literal};")),
                )
            }
            0x13 if pc + 1 < count => {
                let literal = u16_at(bytes, start + (pc + 1) * 2)? as i16;
                (
                    2,
                    format!("const/16 v{a}, {literal}"),
                    Some(format!("v{a} = {literal};")),
                )
            }
            0x14 if pc + 2 < count => {
                let lo = u16_at(bytes, start + (pc + 1) * 2)? as u32;
                let hi = u16_at(bytes, start + (pc + 2) * 2)? as u32;
                let literal = (lo | (hi << 16)) as i32;
                (
                    3,
                    format!("const v{a}, {literal}"),
                    Some(format!("v{a} = {literal};")),
                )
            }
            0x15 if pc + 1 < count => {
                let literal = (u32::from(u16_at(bytes, start + (pc + 1) * 2)?) << 16) as i32;
                (
                    2,
                    format!("const/high16 v{a}, {literal}"),
                    Some(format!("v{a} = {literal};")),
                )
            }
            0x01 => {
                let dest = a & 0xf;
                let src = a >> 4;
                (
                    1,
                    format!("move v{dest}, v{src}"),
                    Some(format!("v{dest} = v{src};")),
                )
            }
            0x90..=0x92 if pc + 1 < count => {
                let args = u16_at(bytes, start + (pc + 1) * 2)?;
                let left = args as u8;
                let right = (args >> 8) as u8;
                if u16::from(left) >= registers || u16::from(right) >= registers {
                    complete = false;
                }
                let (name, operation) = match op {
                    0x90 => ("add-int", "wrapping_add"),
                    0x91 => ("sub-int", "wrapping_sub"),
                    _ => ("mul-int", "wrapping_mul"),
                };
                (
                    2,
                    format!("{name} v{a}, v{left}, v{right}"),
                    Some(format!("v{a} = i32::{operation}(v{left}, v{right});")),
                )
            }
            0xb0..=0xb2 => {
                let dest = a & 0xf;
                let src = a >> 4;
                let (name, operation) = match op {
                    0xb0 => ("add-int/2addr", "wrapping_add"),
                    0xb1 => ("sub-int/2addr", "wrapping_sub"),
                    _ => ("mul-int/2addr", "wrapping_mul"),
                };
                (
                    1,
                    format!("{name} v{dest}, v{src}"),
                    Some(format!("v{dest} = i32::{operation}(v{dest}, v{src});")),
                )
            }
            _ => {
                complete = false;
                decoded.push(json!({"offset_code_units":pc,"word":format!("0x{word:04x}"),"status":"unsupported; decoding stopped"}));
                break;
            }
        };
        decoded.push(json!({"offset_code_units":pc,"instruction":text}));
        if let Some(line) = pseudo {
            pseudocode.push(line);
        }
        pc += width;
    }
    if pc < count
        || !decoded.last().is_some_and(|v| {
            v["instruction"]
                .as_str()
                .is_some_and(|s| s.starts_with("return"))
        })
    {
        complete = false;
    }
    Ok(
        json!({"registers":registers,"instruction_code_units":count,"instructions":decoded,"pseudocode":if complete {Some(pseudocode)} else {None},"complete":complete,"limitations":"Limited move, constants, integer arithmetic and returns; pseudocode is emitted only for fully decoded straight-line methods without exception handlers."}),
    )
}

pub fn inspect(file: &mut (impl Read + Seek), size: u64, header: &[u8]) -> Result<Value, String> {
    if size > 16 * 1024 * 1024 {
        return Ok(json!({"skipped":"DEX exceeds the 16 MiB code inspection limit"}));
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != size {
        return Err("DEX file size changed during inspection".into());
    }
    let class_count = u32_at(header, 96)?;
    let classes_offset = u32_at(header, 100)? as usize;
    let mut methods = Vec::new();
    let mut truncated = class_count > 200;
    for class in 0..class_count.min(200) {
        let pos = classes_offset + class as usize * 32;
        let mut data = u32_at(&bytes, pos + 24)? as usize;
        if data == 0 {
            continue;
        }
        let static_fields = uleb(&bytes, &mut data)?;
        let instance_fields = uleb(&bytes, &mut data)?;
        let direct_methods = uleb(&bytes, &mut data)?;
        let virtual_methods = uleb(&bytes, &mut data)?;
        if u64::from(static_fields)
            + u64::from(instance_fields)
            + u64::from(direct_methods)
            + u64::from(virtual_methods)
            > 10000
        {
            return Err("DEX class data exceeds inspection limits".into());
        }
        for _ in 0..static_fields + instance_fields {
            uleb(&bytes, &mut data)?;
            uleb(&bytes, &mut data)?;
        }
        for count in [direct_methods, virtual_methods] {
            let mut index = 0u32;
            for _ in 0..count {
                index = index
                    .checked_add(uleb(&bytes, &mut data)?)
                    .ok_or("DEX method index overflow")?;
                let _access = uleb(&bytes, &mut data)?;
                let code = uleb(&bytes, &mut data)? as usize;
                if methods.len() >= 40 {
                    truncated = true;
                    continue;
                }
                let name = method_name(&bytes, header, index)?;
                let body = if code == 0 {
                    Value::Null
                } else {
                    instructions(&bytes, code)?
                };
                methods.push(
                    json!({"class_index":class,"method_index":index,"name":name,"code":body}),
                );
            }
        }
    }
    Ok(
        json!({"methods":methods,"truncated":truncated,"limitations":"At most 200 classes and 40 methods; unsupported instructions stop decoding. This is not a general Java decompiler."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_a_simple_method_and_stops_on_unknown_opcode() {
        let mut bytes = vec![0u8; 20];
        bytes[0..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode"], json!(["v0 = 5;", "return v0;"]));
        bytes[16] = 0x6e;
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["complete"], false);
        assert!(result["pseudocode"].is_null());
        assert!(instructions(&bytes[..19], 0).is_err());
    }

    #[test]
    fn decodes_integer_arithmetic_and_validates_registers() {
        let mut bytes = vec![0u8; 26];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&5u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x2112u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x0090u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x0100u16.to_le_bytes());
        bytes[24..26].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode"][2], "v0 = i32::wrapping_add(v0, v1);");
        bytes[23] = 3;
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
    }
}

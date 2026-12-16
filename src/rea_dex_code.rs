#[path = "rea_dex_switch.rs"]
mod switches;
#[path = "rea_dex_objects.rs"]
mod objects;
#[path = "rea_dex_float.rs"]
mod floating;
#[path = "rea_dex_long.rs"]
mod long;
#[path = "rea_dex_calls.rs"]
mod calls;
#[path = "rea_dex_exceptions.rs"]
mod exceptions;
#[path = "rea_dex_structure.rs"]
mod structure;

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

const SELECTED_INSTRUCTION_LIMIT: usize = 1024;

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
    super::dex_refs::text(b, header, name_index)
}

fn field_statement(bytes: &[u8], op: u8, a: u8, index: u16) -> Option<String> {
    let field = super::dex_refs::resolve(bytes, bytes, "field", index.into()).ok()?;
    let ty = field["type"].as_str()?;
    let variant = (op - 0x52) % 7;
    let compatible = match variant {
        0 => matches!(ty, "I" | "F"),
        1 => matches!(ty, "J" | "D"),
        2 => ty.starts_with('[') || (ty.starts_with('L') && ty.ends_with(';')),
        3 => ty == "Z",
        4 => ty == "B",
        5 => ty == "C",
        6 => ty == "S",
        _ => false,
    };
    if !compatible { return None; }
    let owner = &field["class"];
    let name = &field["name"];
    let (reg, place) = if op <= 0x5f {
        (a & 15, format!("v{}[{owner}, {name}]", a >> 4))
    } else {
        (a, format!("static[{owner}, {name}]"))
    };
    let operand = if variant == 1 {
        format!("wide(v{reg}, v{})", u16::from(reg) + 1)
    } else {
        format!("v{reg}")
    };
    if matches!(op, 0x52..=0x58 | 0x60..=0x66) {
        Some(format!("{operand} = {place};"))
    } else {
        Some(format!("{place} = {operand};"))
    }
}

fn array_payload(code: &[u8], pc: usize) -> Result<(usize, u16, u32), String> {
    let at = pc * 2;
    if pc % 2 != 0 || u16_at(code, at)? != 0x0300 {
        return Err("Invalid DEX array payload alignment or kind".into());
    }
    let element_width = u16_at(code, at + 2)?;
    if !matches!(element_width, 1 | 2 | 4 | 8) {
        return Err("Invalid DEX array element width".into());
    }
    let elements = u32_at(code, at + 4)?;
    let width = 4 + (u64::from(elements) * u64::from(element_width)).div_ceil(2);
    if width > (code.len() / 2 - pc) as u64 {
        return Err("Truncated DEX array payload".into());
    }
    Ok((width as usize, element_width, elements))
}

#[cfg(test)]
fn instructions(bytes: &[u8], offset: usize) -> Result<Value, String> {
    instructions_bounded(bytes, offset, 64)
}

fn instructions_bounded(bytes: &[u8], offset: usize, limit: usize) -> Result<Value, String> {
    let start = offset.checked_add(16).filter(|end| *end <= bytes.len()).ok_or("Truncated DEX code header")?;
    let header = &bytes[offset..start];
    let registers = u16_at(header, 0)?;
    let incoming = u16_at(header, 2)?;
    if incoming > registers { return Err("DEX incoming registers exceed method register count".into()); }
    let tries = u16_at(header, 6)?;
    let count = u32_at(header, 12)? as usize;
    let end = start
        .checked_add(count.checked_mul(2).ok_or("DEX code overflow")?)
        .ok_or("DEX code overflow")?;
    if end > bytes.len() {
        return Err("DEX instructions exceed file".into());
    }
    let mut pc = 0usize;
    let mut decoded = Vec::new();
    let mut pseudocode = Vec::new();
    let mut pending_result = None;
    let mut result_offsets = std::collections::BTreeSet::new();
    let mut literal_budget = 4096usize;
    let mut complete = true;
    let mut targets = std::collections::BTreeSet::new();
    let mut starts = std::collections::BTreeSet::new();
    let mut after_terminal = Vec::new();
    let mut payloads = std::collections::BTreeSet::new();
    let mut payload_references = std::collections::BTreeSet::new();
    let mut data_payloads = Vec::new();
    let mut previous_data_end = None;
    let mut payload_padding = std::collections::BTreeSet::new();
    let mut switch_case_budget = 512usize;
    let mut conditional = None;
    let mut simple_structure = limit == SELECTED_INSTRUCTION_LIMIT;
    while pc < count && decoded.len() + data_payloads.len() < limit {
        let word = u16_at(bytes, start + pc * 2)?;
        let op = word as u8;
        let a = (word >> 8) as u8;
        let follows_terminal = decoded.last().and_then(|row: &Value| row["instruction"].as_str())
            .is_some_and(|line| line.starts_with("return") || line.starts_with("throw ") || line.starts_with("goto "));
        if word == 0 && pc % 2 == 1 && pc + 1 < count
            && (follows_terminal || previous_data_end == Some(pc))
            && matches!(u16_at(bytes, start + (pc + 1) * 2)?, 0x0100 | 0x0200 | 0x0300)
        {
            payload_padding.insert(pc);
            pc += 1;
            previous_data_end = Some(pc);
            continue;
        }
        if matches!(word,0x0100 | 0x0200 | 0x0300) {
            let (width, payload) = if word == 0x0300 {
                let (width, element_width, element_count) = array_payload(&bytes[start..end], pc)?;
                let sample_count = element_count.min(16);
                let element_bytes = usize::from(element_width);
                let data_start = start + pc * 2 + 8;
                let sample_end = data_start + sample_count as usize * element_bytes;
                let sample: Vec<_> = bytes[data_start..sample_end].chunks_exact(element_bytes)
                    .map(|chunk| {
                        let mut bits = [0; 8];
                        bits[..element_bytes].copy_from_slice(chunk);
                        format!("0x{:0digits$x}", u64::from_le_bytes(bits), digits = element_bytes * 2)
                    })
                    .collect();
                (width, json!({"offset_code_units":pc,"width_code_units":width,
                    "kind":"array-data","element_width":element_width,"element_count":element_count,
                    "sample_raw_bits":sample,"sample_truncated":sample_count < element_count}))
            } else {
                let table = switches::table(bytes,start,pc,count,0)?;
                (table.width, json!({"offset_code_units":pc,"width_code_units":table.width,
                    "kind":if word == 0x0100 {"packed-switch"} else {"sparse-switch"},
                    "case_count":table.case_count}))
            };
            complete &= follows_terminal || previous_data_end == Some(pc);
            payloads.insert(pc);
            data_payloads.push(payload);
            pc += width;
            previous_data_end = Some(pc);
            continue;
        }
        if (matches!(op, 0x0f | 0x11 | 0x13 | 0x14 | 0x15 | 0x90..=0x97)
            && u16::from(a) >= registers)
            || (matches!(op, 0x12 | 0x01 | 0x07 | 0x7b | 0x7c | 0xb0..=0xb7)
                && u16::from(a & 0xf) >= registers)
            || (matches!(op, 0x01 | 0x07 | 0x7b | 0x7c | 0xb0..=0xb7)
                && u16::from(a >> 4) >= registers)
            || (op == 0x0e && a != 0)
        {
            complete = false;
        }
        let previous_result = pending_result.take();
        let mut branch = None;
        let mut switch_details = None;
        let (width, text, pseudo) = match op {
            0x00 if word == 0 => (1, "nop".to_owned(), Some("nop;".to_owned())),
            0x0d if tries != 0 && u16::from(a) < registers => {
                (1, format!("move-exception v{a}"), Some(format!("v{a} = caught_exception;")))
            }
            0x0e => (1, "return-void".to_owned(), Some("return;".to_owned())),
            0x10 => {
                if u16::from(a) + 1 >= registers {
                    return Err("DEX wide return register pair out of bounds".into());
                }
                (1, format!("return-wide v{a}"),
                    Some(format!("return wide(v{a}, v{});", u16::from(a) + 1)))
            }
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
            0x16..=0x19 => {
                let width = match op { 0x17 => 3, 0x18 => 5, _ => 2 };
                if pc + width > count { return Err("Truncated DEX wide constant".into()); }
                if u16::from(a) + 1 >= registers { return Err("DEX wide constant register pair out of bounds".into()); }
                let at = start + (pc + 1) * 2;
                let bits = match op {
                    0x16 => u16_at(bytes, at)? as i16 as i64 as u64,
                    0x17 => u32_at(bytes, at)? as i32 as i64 as u64,
                    0x18 => u64::from(u32_at(bytes, at)?) | (u64::from(u32_at(bytes, at + 4)?) << 32),
                    _ => u64::from(u16_at(bytes, at)?) << 48,
                };
                let name = match op { 0x16 => "const-wide/16", 0x17 => "const-wide/32", 0x18 => "const-wide", _ => "const-wide/high16" };
                (width, format!("{name} v{a}, 0x{bits:016x}"),
                    Some(format!("wide(v{a}, v{}) = 0x{bits:016x};", u16::from(a) + 1)))
            }
            0x15 if pc + 1 < count => {
                let literal = (u32::from(u16_at(bytes, start + (pc + 1) * 2)?) << 16) as i32;
                (
                    2,
                    format!("const/high16 v{a}, {literal}"),
                    Some(format!("v{a} = {literal};")),
                )
            }
            0x04..=0x06 => {
                if op == 0x06 && a != 0 { return Err("Invalid DEX move-wide/16 reserved bits".into()); }
                let width = usize::from(op - 3);
                if pc + width > count { return Err("Truncated DEX wide move".into()); }
                let (dest, source, name) = match op {
                    0x04 => (u16::from(a & 15), u16::from(a >> 4), "move-wide"),
                    0x05 => (u16::from(a), u16_at(bytes, start + (pc + 1) * 2)?, "move-wide/from16"),
                    _ => (u16_at(bytes, start + (pc + 1) * 2)?, u16_at(bytes, start + (pc + 2) * 2)?, "move-wide/16"),
                };
                if u32::from(dest) + 1 >= u32::from(registers) || u32::from(source) + 1 >= u32::from(registers) {
                    return Err("DEX wide move register pair out of bounds".into());
                }
                (width, format!("{name} v{dest}, v{source}"),
                    Some(format!("wide(v{dest}, v{}) = wide(v{source}, v{});", dest + 1, source + 1)))
            }
            0x01 | 0x07 => {
                let dest = a & 0xf;
                let src = a >> 4;
                let name = if op == 0x07 { "move-object" } else { "move" };
                (
                    1,
                    format!("{name} v{dest}, v{src}"),
                    Some(format!("v{dest} = v{src};")),
                )
            }
            0x03 | 0x09 if pc + 2 < count => {
                if a != 0 { return Err("Invalid DEX move/16 reserved bits".into()); }
                let dest = u16_at(bytes, start + (pc + 1) * 2)?;
                let source = u16_at(bytes, start + (pc + 2) * 2)?;
                if dest >= registers || source >= registers {
                    return Err("DEX move/16 register out of bounds".into());
                }
                let name = if op == 0x03 { "move/16" } else { "move-object/16" };
                (3, format!("{name} v{dest}, v{source}"), Some(format!("v{dest} = v{source};")))
            }
            0x02 | 0x08 if pc + 1 < count => {
                let source = u16_at(bytes, start + (pc + 1) * 2)?;
                if u16::from(a) >= registers || source >= registers {
                    return Err("DEX move/from16 register out of bounds".into());
                }
                let name = if op == 0x02 {
                    "move/from16"
                } else {
                    "move-object/from16"
                };
                (
                    2,
                    format!("{name} v{a}, v{source}"),
                    Some(format!("v{a} = v{source};")),
                )
            }
            0x44..=0x51 if pc + 1 < count => {
                let args = u16_at(bytes, start + (pc + 1) * 2)?;
                let array = args as u8;
                let index = (args >> 8) as u8;
                if [a, array, index].iter().any(|r| u16::from(*r) >= registers) {
                    return Err("DEX array register out of bounds".into());
                }
                let wide = matches!(op, 0x45 | 0x4c);
                if wide && u16::from(a) + 1 >= registers {
                    return Err("DEX wide array register pair out of bounds".into());
                }
                let value = if wide { format!("wide(v{a}, v{})", u16::from(a) + 1) } else { format!("v{a}") };
                let names = ["aget", "aget-wide", "aget-object", "aget-boolean", "aget-byte", "aget-char", "aget-short",
                    "aput", "aput-wide", "aput-object", "aput-boolean", "aput-byte", "aput-char", "aput-short"];
                let name = names[usize::from(op - 0x44)];
                let kind = (op - 0x44) % 7;
                let typed = match kind { 3 => Some("boolean"), 4 => Some("byte"), 5 => Some("char"), 6 => Some("short"), _ => None };
                let expression = match (op <= 0x4a, typed) {
                    (true, Some(kind)) => format!("{value} = array_get_{kind}(v{array}, v{index});"),
                    (false, Some(kind)) => format!("array_put_{kind}(v{array}, v{index}, {value});"),
                    (true, None) => format!("{value} = v{array}[v{index}];"),
                    (false, None) => format!("v{array}[v{index}] = {value};"),
                };
                (2, format!("{name} v{a}, v{array}, v{index}"), Some(expression))
            }
            0x7f | 0x80 | 0x82 | 0x83 | 0x85..=0x8c => floating::decode(registers, op, a)?,
            0x81 | 0x84 => {
                let dest = u16::from(a & 15);
                let source = u16::from(a >> 4);
                let wide_dest = op == 0x81;
                if dest >= registers || source >= registers
                    || (wide_dest && dest + 1 >= registers)
                    || (!wide_dest && source + 1 >= registers) {
                    return Err("DEX integer width conversion register out of bounds".into());
                }
                let (name, expression) = if wide_dest {
                    ("int-to-long", format!("wide(v{dest}, v{}) = (v{source} as i32) as i64;", dest + 1))
                } else {
                    ("long-to-int", format!("v{dest} = wide(v{source}, v{}) as i32;", source + 1))
                };
                (1, format!("{name} v{dest}, v{source}"), Some(expression))
            }
            0x8d..=0x8f => {
                let dest = a & 15;
                let source = a >> 4;
                if [dest, source].iter().any(|r| u16::from(*r) >= registers) {
                    return Err("DEX conversion register out of bounds".into());
                }
                let (name, cast) = match op {
                    0x8d => ("int-to-byte", "i8"),
                    0x8e => ("int-to-char", "u16"),
                    _ => ("int-to-short", "i16"),
                };
                (1, format!("{name} v{dest}, v{source}"),
                    Some(format!("v{dest} = (v{source} as {cast}) as i32;")))
            }
            0x7d | 0x7e => {
                let dest = u16::from(a & 15);
                let source = u16::from(a >> 4);
                if dest + 1 >= registers || source + 1 >= registers {
                    return Err("DEX long unary register pair out of bounds".into());
                }
                let value = format!("wide(v{source}, v{})", source + 1);
                let (name, expression) = if op == 0x7d {
                    ("neg-long", format!("i64::wrapping_neg({value})"))
                } else {
                    ("not-long", format!("!{value}"))
                };
                (1, format!("{name} v{dest}, v{source}"),
                    Some(format!("wide(v{dest}, v{}) = {expression};", dest + 1)))
            }
            0x7b | 0x7c => {
                let dest = a & 0xf;
                let src = a >> 4;
                if [dest, src].iter().any(|register| u16::from(*register) >= registers) {
                    return Err("DEX unary register out of bounds".into());
                }
                let (name, expr) = if op == 0x7b {
                    ("neg-int", format!("i32::wrapping_neg(v{src})"))
                } else {
                    ("not-int", format!("!v{src}"))
                };
                (
                    1,
                    format!("{name} v{dest}, v{src}"),
                    Some(format!("v{dest} = {expr};")),
                )
            }
            0x1a | 0x1b if pc + (if op == 0x1a { 1 } else { 2 }) < count => {
                let at = start + (pc + 1) * 2;
                let (width, name, index) = if op == 0x1a {
                    (2, "const-string", u32::from(u16_at(bytes, at)?))
                } else {
                    (3, "const-string/jumbo", u32_at(bytes, at)?)
                };
                let line = super::dex_refs::text(bytes, bytes, index).ok()
                    .filter(|_| u16::from(a) < registers)
                    .map(|text| format!("v{a} = {};", json!(text)));
                let line = line.filter(|value| value.len() <= literal_budget);
                literal_budget -= line.as_ref().map_or(0, String::len);
                complete &= line.is_some();
                (width, format!("{name} v{a}, string@{index}"), line)
            }
            0x1c | 0x1f | 0x20 | 0x22..=0x25 =>
                objects::decode(bytes,start,pc,count,registers,op,a,&mut pending_result)?,
            0x21 => {
                let left = a & 15; let right = a >> 4;
                if u16::from(left) >= registers || u16::from(right) >= registers { return Err("DEX array register out of bounds".into()); }
                (1, format!("array-length v{left}, v{right}"), Some(format!("v{left} = v{right}.length;")))
            }
            0x26 if pc + 2 < count => {
                if u16::from(a) >= registers {
                    return Err("DEX fill-array-data register out of bounds".into());
                }
                let displacement = u32_at(bytes, start + (pc + 1) * 2)? as i32;
                let target = pc as i64 + i64::from(displacement);
                if target < 0 || target >= count as i64 {
                    return Err("Invalid DEX array payload offset".into());
                }
                let (_, element_width, elements) = array_payload(&bytes[start..end], target as usize)?;
                payload_references.insert(target as usize);
                (3, format!("fill-array-data v{a}, payload@{target} ({elements} × {element_width} bytes)"),
                    Some(format!("dex::fill_array_data(v{a}, payload@{target});")))
            }
            0x27 if u16::from(a) < registers => (1, format!("throw v{a}"), Some(format!("throw v{a};"))),
            0x1d | 0x1e => {
                if u16::from(a) >= registers { return Err("DEX monitor register out of bounds".into()); }
                let (name, operation) = if op == 0x1d { ("monitor-enter", "monitor_enter") }
                    else { ("monitor-exit", "monitor_exit") };
                (1, format!("{name} v{a}"), Some(format!("dex::{operation}(v{a});")))
            }
            0x27 => return Err("DEX throw register out of bounds".into()),
            0x0a..=0x0c => {
                result_offsets.insert(pc);
                complete &= previous_result == Some(op) && (op != 0x0b || u16::from(a) + 1 < registers);
                if u16::from(a) >= registers {
                    return Err("DEX result register out of bounds".into());
                }
                let name = match op {
                    0x0a => "move-result",
                    0x0b => "move-result-wide",
                    _ => "move-result-object",
                };
                let dest = if op == 0x0b {
                    format!("wide(v{a}, v{})", u16::from(a) + 1)
                } else { format!("v{a}") };
                (1, format!("{name} v{a}"), Some(format!("{dest} = result;")))
            }
            0x52..=0x6d if pc + 1 < count => {
                let index = u16_at(bytes, start + (pc + 1) * 2)?;
                let names = [
                    "iget",
                    "iget-wide",
                    "iget-object",
                    "iget-boolean",
                    "iget-byte",
                    "iget-char",
                    "iget-short",
                    "iput",
                    "iput-wide",
                    "iput-object",
                    "iput-boolean",
                    "iput-byte",
                    "iput-char",
                    "iput-short",
                    "sget",
                    "sget-wide",
                    "sget-object",
                    "sget-boolean",
                    "sget-byte",
                    "sget-char",
                    "sget-short",
                    "sput",
                    "sput-wide",
                    "sput-object",
                    "sput-boolean",
                    "sput-byte",
                    "sput-char",
                    "sput-short",
                ];
                let name = names[usize::from(op - 0x52)];
                let operands = if op <= 0x5f {
                    let left = a & 15;
                    let right = a >> 4;
                    if u16::from(left) >= registers || u16::from(right) >= registers {
                        return Err("DEX field register out of bounds".into());
                    }
                    format!("v{left}, v{right}")
                } else {
                    if u16::from(a) >= registers {
                        return Err("DEX field register out of bounds".into());
                    }
                    format!("v{a}")
                };
                let value_register = if op <= 0x5f {a & 15} else {a};
                if (op - 0x52) % 7 == 1 && u16::from(value_register) + 1 >= registers {
                    return Err("DEX wide field register pair out of bounds".into());
                }
                let line = field_statement(bytes, op, a, index);
                let line = line.filter(|value| value.len() <= literal_budget);
                literal_budget -= line.as_ref().map_or(0, String::len);
                complete &= line.is_some();
                (2, format!("{name} {operands}, field@{index}"), line)
            }
            0x6e..=0x72 if pc + 2 < count => {
                let argument_count = usize::from(a >> 4);
                if argument_count > 5 {
                    return Err("Invalid DEX invoke argument count".into());
                }
                let method = u16_at(bytes, start + (pc + 1) * 2)?;
                let packed = u16_at(bytes, start + (pc + 2) * 2)?;
                let args = [
                    (packed & 15) as u8,
                    ((packed >> 4) & 15) as u8,
                    ((packed >> 8) & 15) as u8,
                    ((packed >> 12) & 15) as u8,
                    a & 15,
                ];
                if args[..argument_count]
                    .iter()
                    .any(|&r| u16::from(r) >= registers)
                {
                    return Err("DEX invoke register out of bounds".into());
                }
                let name = match op {
                    0x6e => "invoke-virtual",
                    0x6f => "invoke-super",
                    0x70 => "invoke-direct",
                    0x71 => "invoke-static",
                    _ => "invoke-interface",
                };
                let operands = args[..argument_count]
                    .iter()
                    .map(|r| format!("v{r}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let regs = args[..argument_count].iter().copied().map(u16::from).collect::<Vec<_>>();
                let call = calls::statement(bytes, method, name, &regs, &mut literal_budget);
                complete &= call.is_some();
                pending_result = call.as_ref().map(|(_, kind)| *kind);
                (3, format!("{name} {{{operands}}}, method@{method}"), call.map(|(line, _)| line))
            }
            0x74..=0x78 if pc + 2 < count => {
                let method = u16_at(bytes, start + (pc + 1) * 2)?;
                let first = u16_at(bytes, start + (pc + 2) * 2)?;
                if u32::from(first) + u32::from(a) > u32::from(registers) {
                    return Err("DEX invoke range out of bounds".into());
                }
                let name = match op {
                    0x74 => "invoke-virtual/range",
                    0x75 => "invoke-super/range",
                    0x76 => "invoke-direct/range",
                    0x77 => "invoke-static/range",
                    _ => "invoke-interface/range",
                };
                let regs = (first..first + u16::from(a)).collect::<Vec<_>>();
                let call = calls::statement(bytes, method, name, &regs, &mut literal_budget);
                complete &= call.is_some();
                pending_result = call.as_ref().map(|(_, kind)| *kind);
                (
                    3,
                    format!("{name} first=v{first}, count={a}, method@{method}"),
                    call.map(|(line, _)| line),
                )
            }
            0x28 | 0x29 | 0x2a
                if (op == 0x28)
                    || (op == 0x29 && pc + 1 < count)
                    || (op == 0x2a && pc + 2 < count) =>
            {
                if op != 0x28 && a != 0 { complete = false; }
                let (width, displacement) = match op {
                    0x28 => (1, i32::from(a as i8)),
                    0x29 => (2, i32::from(u16_at(bytes, start + (pc + 1) * 2)? as i16)),
                    _ => {
                        let lo = u32::from(u16_at(bytes, start + (pc + 1) * 2)?);
                        let hi = u32::from(u16_at(bytes, start + (pc + 2) * 2)?);
                        (3, (lo | (hi << 16)) as i32)
                    }
                };
                let target = pc as i64 + i64::from(displacement);
                if displacement == 0 || target < 0 || target >= count as i64 {
                    return Err("Invalid DEX branch target".into());
                }
                branch = Some(target as usize);
                (width, format!("goto {target}"), Some(format!("goto L{target};")))
            }
            0x2b | 0x2c if pc + 2 < count => {
                if u16::from(a) >= registers {return Err("DEX switch register out of bounds".into());}
                let displacement = u32_at(bytes,start + (pc + 1) * 2)? as i32;
                let payload = pc as i64 + i64::from(displacement);
                if payload < 0 || payload >= count as i64 {return Err("Invalid DEX switch payload offset".into());}
                let payload = payload as usize;
                let expected = if op == 0x2b {0x0100} else {0x0200};
                if u16_at(bytes,start + payload * 2)? != expected {return Err("DEX switch payload kind mismatch".into());}
                let table = switches::table(bytes,start,payload,count,switch_case_budget.min(128))?;
                switch_case_budget -= table.cases.len();
                let cases_truncated = table.cases.len() < table.case_count;
                complete &= !cases_truncated;
                let default = pc + 3;
                if default >= count {return Err("DEX switch default is outside method".into());}
                targets.insert(default);
                payload_references.insert(payload);
                let mut cases = Vec::with_capacity(table.cases.len());
                let mut line = format!("switch (v{a} as i32) {{");
                for (key,relative) in table.cases {
                    let target = pc as i64 + i64::from(relative);
                    if target < 0 || target >= count as i64 {return Err("Invalid DEX switch case target".into());}
                    targets.insert(target as usize);
                    cases.push(json!({"key":key,"target_code_units":target}));
                    line.push_str(&format!(" case {key}: goto L{target};"));
                }
                line.push_str(&format!(" default: goto L{default}; }}"));
                let pseudo = if line.len() <= literal_budget {
                    literal_budget -= line.len(); Some(line)
                } else {complete = false; None};
                switch_details = Some(json!({"payload_code_units":payload,"default_code_units":default,"case_count":table.case_count,"cases_truncated":cases_truncated,"cases":cases}));
                let name = if op == 0x2b {"packed-switch"} else {"sparse-switch"};
                (3,format!("{name} v{a}, payload@{payload}"),pseudo)
            }
            0x2d..=0x30 if pc + 1 < count => {
                let operands = u16_at(bytes, start + (pc + 1) * 2)?;
                let left = operands & 255;
                let right = operands >> 8;
                let double = op >= 0x2f;
                if u16::from(a) >= registers || left >= registers || right >= registers
                    || (double && (left + 1 >= registers || right + 1 >= registers)) {
                    return Err("DEX floating comparison register out of bounds".into());
                }
                let name = match op { 0x2d => "cmpl-float", 0x2e => "cmpg-float", 0x2f => "cmpl-double", _ => "cmpg-double" };
                let nan_result = if matches!(op,0x2d|0x2f) { -1 } else { 1 };
                let value = |reg: u16| if double { format!("f64::from_bits(wide(v{reg}, v{}) as u64)", reg + 1) }
                    else { format!("f32::from_bits(v{reg} as u32)") };
                (2, format!("{name} v{a}, v{left}, v{right}"),
                    Some(format!("v{a} = dex::compare_float({}, {}, nan_result = {nan_result});", value(left), value(right))))
            }
            0x31 if pc + 1 < count => {
                let operands = u16_at(bytes, start + (pc + 1) * 2)?;
                let left = operands & 255;
                let right = operands >> 8;
                if u16::from(a) >= registers || left + 1 >= registers || right + 1 >= registers {
                    return Err("DEX long comparison register out of bounds".into());
                }
                (2, format!("cmp-long v{a}, v{left}, v{right}"),
                    Some(format!("v{a} = compare_i64(wide(v{left}, v{}), wide(v{right}, v{}));", left + 1, right + 1)))
            }
            0x32..=0x3d if pc + 1 < count => {
                let displacement = u16_at(bytes, start + (pc + 1) * 2)? as i16;
                let target = pc as i64 + i64::from(displacement);
                if displacement == 0 || target < 0 || target >= count as i64 {
                    return Err("Invalid DEX branch target".into());
                }
                let condition = match op {
                    0x32 | 0x38 => "eq",
                    0x33 | 0x39 => "ne",
                    0x34 | 0x3a => "lt",
                    0x35 | 0x3b => "ge",
                    0x36 | 0x3c => "gt",
                    _ => "le",
                };
                let (left, right) = if op <= 0x37 {
                    (a & 15, Some(a >> 4))
                } else {
                    (a, None)
                };
                if u16::from(left) >= registers || right.is_some_and(|r| u16::from(r) >= registers) {
                    complete = false;
                }
                let rhs = right.map_or_else(|| "0".to_owned(), |r| format!("v{r}"));
                let operator = ["==", "!=", "<", ">=", ">", "<="][usize::from((op - 0x32) % 6)];
                if simple_structure {
                    if conditional.is_some() {
                        simple_structure = false;
                    } else {
                        conditional = Some((decoded.len(), format!("v{left} {operator} {rhs}")));
                    }
                }
                branch = Some(target as usize);
                (2, format!("if-{condition} v{left}, {rhs}, {target}"),
                    Some(format!("if (v{left} {operator} {rhs}) goto L{target};")))
            }
            0x9b..=0xa5 => long::decode(bytes, start, pc, count, registers, op, a)?,
            0xa6..=0xaf | 0xc6..=0xcf => {
                let operands = if op < 0xc6 {
                    if pc + 1 >= count { return Err("Truncated DEX floating arithmetic".into()); }
                    u16_at(bytes, start + (pc + 1) * 2)?
                } else { 0 };
                floating::arithmetic(registers, op, a, operands)?
            }
            0x98..=0x9a | 0xb8..=0xba => {
                let two_address = op >= 0xb8;
                let (dest, left, distance, width) = if two_address {
                    (u16::from(a & 15), u16::from(a & 15), u16::from(a >> 4), 1)
                } else {
                    if pc + 1 >= count { return Err("Truncated DEX integer shift".into()); }
                    let operands = u16_at(bytes, start + (pc + 1) * 2)?;
                    (u16::from(a), operands & 255, operands >> 8, 2)
                };
                if [dest, left, distance].iter().any(|r| *r >= registers) {
                    return Err("DEX integer shift register out of bounds".into());
                }
                let kind = if two_address { op - 0xb8 } else { op - 0x98 };
                let (name, expression) = match kind {
                    0 => ("shl-int", format!("i32::wrapping_shl(v{left}, (v{distance} as u32) & 31)")),
                    1 => ("shr-int", format!("(v{left} as i32) >> ((v{distance} as u32) & 31)")),
                    _ => ("ushr-int", format!("((v{left} as u32) >> ((v{distance} as u32) & 31)) as i32")),
                };
                let suffix = if two_address { "/2addr" } else { "" };
                let instruction = if two_address { format!("{name}{suffix} v{dest}, v{distance}") }
                    else { format!("{name} v{dest}, v{left}, v{distance}") };
                (width, instruction, Some(format!("v{dest} = {expression};")))
            }
            0x90..=0x97 if pc + 1 < count => {
                let args = u16_at(bytes, start + (pc + 1) * 2)?;
                let left = args as u8;
                let right = (args >> 8) as u8;
                if u16::from(left) >= registers || u16::from(right) >= registers {
                    complete = false;
                }
                let (name, operation) = match op {
                    0x90 => ("add-int", "wrapping_add"),
                    0x91 => ("sub-int", "wrapping_sub"),
                    0x92 => ("mul-int", "wrapping_mul"),
                    0x93 => ("div-int", "div_int"),
                    0x94 => ("rem-int", "rem_int"),
                    0x95 => ("and-int", "bitand"),
                    0x96 => ("or-int", "bitor"),
                    _ => ("xor-int", "bitxor"),
                };
                let expr = match operation {
                    "div_int" | "rem_int" => format!("dex::{operation}(v{left}, v{right})"),
                    "bitand" => format!("v{left} & v{right}"),
                    "bitor" => format!("v{left} | v{right}"),
                    "bitxor" => format!("v{left} ^ v{right}"),
                    _ => format!("i32::{operation}(v{left}, v{right})"),
                };
                (
                    2,
                    format!("{name} v{a}, v{left}, v{right}"),
                    Some(format!("v{a} = {expr};")),
                )
            }
            0xd0..=0xd7 if pc + 1 < count => {
                let dest = a & 15;
                let source = a >> 4;
                if [dest, source].iter().any(|r| u16::from(*r) >= registers) {
                    return Err("DEX literal arithmetic register out of bounds".into());
                }
                let literal = u16_at(bytes, start + (pc + 1) * 2)? as i16;
                let (name, expression) = match op {
                    0xd0 => ("add-int/lit16", format!("i32::wrapping_add(v{source}, {literal})")),
                    0xd1 => ("rsub-int", format!("i32::wrapping_sub({literal}, v{source})")),
                    0xd2 => ("mul-int/lit16", format!("i32::wrapping_mul(v{source}, {literal})")),
                    0xd3 => ("div-int/lit16", format!("dex::div_int(v{source}, {literal})")),
                    0xd4 => ("rem-int/lit16", format!("dex::rem_int(v{source}, {literal})")),
                    0xd5 => ("and-int/lit16", format!("v{source} & {literal}")),
                    0xd6 => ("or-int/lit16", format!("v{source} | {literal}")),
                    _ => ("xor-int/lit16", format!("v{source} ^ {literal}")),
                };
                (2, format!("{name} v{dest}, v{source}, {literal}"), Some(format!("v{dest} = {expression};")))
            }
            0xd8..=0xe2 if pc + 1 < count => {
                let operands = u16_at(bytes, start + (pc + 1) * 2)?;
                let source = operands as u8;
                let literal = ((operands >> 8) as u8) as i8;
                if u16::from(a) >= registers || u16::from(source) >= registers {
                    complete = false;
                }
                let (name, expression) = match op {
                    0xd8 => (
                        "add-int/lit8",
                        format!("i32::wrapping_add(v{source}, {literal})"),
                    ),
                    0xda => (
                        "mul-int/lit8",
                        format!("i32::wrapping_mul(v{source}, {literal})"),
                    ),
                    0xd9 => ("rsub-int/lit8", format!("i32::wrapping_sub({literal}, v{source})")),
                    0xdb => ("div-int/lit8", format!("dex::div_int(v{source}, {literal})")),
                    0xdc => ("rem-int/lit8", format!("dex::rem_int(v{source}, {literal})")),
                    0xe0 => ("shl-int/lit8", format!("i32::wrapping_shl(v{source}, ({} as u32) & 31)", i32::from(literal))),
                    0xe1 => ("shr-int/lit8", format!("(v{source} as i32) >> (({} as u32) & 31)", i32::from(literal))),
                    0xe2 => ("ushr-int/lit8", format!("((v{source} as u32) >> (({} as u32) & 31)) as i32", i32::from(literal))),
                    0xdd => ("and-int/lit8", format!("v{source} & {literal}")),
                    0xde => ("or-int/lit8", format!("v{source} | {literal}")),
                    _ => ("xor-int/lit8", format!("v{source} ^ {literal}")),
                };
                (
                    2,
                    format!("{name} v{a}, v{source}, {literal}"),
                    Some(format!("v{a} = {expression};")),
                )
            }
            0xbb..=0xc5 => long::decode(bytes, start, pc, count, registers, op, a)?,
            0xb0..=0xb7 => {
                let dest = a & 0xf;
                let src = a >> 4;
                let (name, operation) = match op {
                    0xb0 => ("add-int/2addr", "wrapping_add"),
                    0xb1 => ("sub-int/2addr", "wrapping_sub"),
                    0xb2 => ("mul-int/2addr", "wrapping_mul"),
                    0xb3 => ("div-int/2addr", "div_int"),
                    0xb4 => ("rem-int/2addr", "rem_int"),
                    0xb5 => ("and-int/2addr", "bitand"),
                    0xb6 => ("or-int/2addr", "bitor"),
                    _ => ("xor-int/2addr", "bitxor"),
                };
                let expr = match operation {
                    "div_int" | "rem_int" => format!("dex::{operation}(v{dest}, v{src})"),
                    "bitand" => format!("v{dest} & v{src}"),
                    "bitor" => format!("v{dest} | v{src}"),
                    "bitxor" => format!("v{dest} ^ v{src}"),
                    _ => format!("i32::{operation}(v{dest}, v{src})"),
                };
                (
                    1,
                    format!("{name} v{dest}, v{src}"),
                    Some(format!("v{dest} = {expr};")),
                )
            }
            _ => {
                complete = false;
                decoded.push(json!({"offset_code_units":pc,"word":format!("0x{word:04x}"),"status":"unsupported; decoding stopped"}));
                break;
            }
        };
        let mut item = json!({"offset_code_units":pc,"instruction":text});
        starts.insert(pc);
        if let Some(details) = switch_details {item["switch"] = details;}
        if let Some(target) = branch {
            targets.insert(target);
            item["target_code_units"] = json!(target);
        }
        if matches!(op, 0x0e..=0x11 | 0x27 | 0x28..=0x2a) && pc + width < count {
            after_terminal.push(pc + width);
        }
        let reference = match op {
            0x1a => Some(("string", u32::from(u16_at(bytes, start + (pc + 1) * 2)?))),
            0x1b => Some((
                "string",
                u32::from(u16_at(bytes, start + (pc + 1) * 2)?)
                    | (u32::from(u16_at(bytes, start + (pc + 2) * 2)?) << 16),
            )),
            0x1c | 0x1f | 0x20 | 0x22..=0x25 => Some(("type", u32::from(u16_at(bytes, start + (pc + 1) * 2)?))),
            0x52..=0x6d => Some(("field", u32::from(u16_at(bytes, start + (pc + 1) * 2)?))),
            0x6e..=0x72 | 0x74..=0x78 => {
                Some(("method", u32::from(u16_at(bytes, start + (pc + 1) * 2)?)))
            }
            _ => None,
        };
        if let Some((kind, index)) = reference {
            item["reference"] = json!({"kind":kind,"index":index});
        }
        decoded.push(item);
        if let Some(line) = pseudo {
            pseudocode.push((pc, line));
        }
        pc += width;
    }
    complete &= targets.is_disjoint(&result_offsets);
    if pc == count && !payload_references.is_subset(&payloads) {
        return Err("DEX payload reference points inside an instruction or data".into());
    }
    complete &= payloads == payload_references;
    if pc == count && !targets.is_subset(&starts) {
        return Err("DEX branch points inside an instruction".into());
    }
    let monitor_operations: Vec<Value> = decoded.iter().filter_map(|row| {
        let instruction = row["instruction"].as_str()?;
        let (kind, register) = instruction.split_once(' ')?;
        if !matches!(kind,"monitor-enter"|"monitor-exit") {return None;}
        Some(json!({"operation":kind,"register":register,"offset_code_units":row["offset_code_units"]}))
    }).collect();
    let synchronization = if monitor_operations.is_empty() {Value::Null}
        else {json!({"operations":monitor_operations,"scope":"Decoded monitor operations only. Object aliases, lock balance and exceptional runtime paths are unverified."})};
    let stop_reason = if pc == count { "end" }
        else if decoded.last().is_some_and(|row| row["status"].is_string()) { "unsupported_instruction" }
        else { "instruction_limit" };
    if tries != 0 {
        let mut body = json!({"registers":registers,"instruction_code_units":count,
            "decoded_all":pc == count,"decoded_code_units":pc,"instruction_limit":limit,"stop_reason":stop_reason,"synchronization":synchronization,"data_payloads":data_payloads,"instructions":decoded,"pseudocode":null,"complete":false,
            "limitations":"Structured pseudocode requires disjoint protected ranges, no jumps and terminating catch blocks with acyclic nesting up to four levels. Labeled pseudocode lists ordered catch clauses over half-open protected ranges. DEX integer division and remainder throw on zero."});
        match exceptions::parse(bytes, bytes, offset, &body) {
            Ok(table) => {
                for handler in table["handlers"].as_array().into_iter().flatten() {
                    for clause in handler["clauses"].as_array().into_iter().flatten() {
                        if let Some(target) = clause["target_code_units"].as_u64() {
                            complete &= !result_offsets.contains(&(target as usize));
                        }
                    }
                }
                if complete && pc == count && pseudocode.len() == starts.len() {
                    let (style, rendered) = if targets.is_empty() {
                        ("structured", exceptions::render(&table, &pseudocode))
                    } else {
                        ("labeled", exceptions::labeled(&table, &body, &pseudocode))
                    };
                    if let Some(lines) = rendered {
                        body["pseudocode_style"] = json!(style);
                        body["pseudocode"] = json!(lines);
                        body["complete"] = json!(true);
                    }
                }
                body["exceptions"] = table;
            }
            Err(error) => body["exceptions_error"] = json!(error),
        }
        return Ok(body);
    }
    if after_terminal.iter().any(|offset| !targets.contains(offset) && !payloads.contains(offset) && !payload_padding.contains(offset)) {
        complete = false;
    }
    let mut lines = Vec::new();
    let structured = if simple_structure && complete && pc == count && payloads.is_empty()
        && pseudocode.len() == decoded.len() {
        conditional.and_then(|(index, condition)| structure::render(&decoded, &pseudocode, index, &condition))
    } else {
        None
    };
    if complete {
        for (offset, line) in pseudocode {
            if targets.contains(&offset) { lines.push(format!("L{offset}:")); }
            lines.push(line);
        }
    }
    if pc < count
        || !decoded.last().is_some_and(|v| {
            v["instruction"]
                .as_str()
                .is_some_and(|s| s.starts_with("return") || s.starts_with("throw "))
        })
    {
        complete = false;
    }
    let mut body = json!({"registers":registers,"instruction_code_units":count,"decoded_all":pc == count,"decoded_code_units":pc,"instruction_limit":limit,"stop_reason":stop_reason,"synchronization":synchronization,"data_payloads":data_payloads,"instructions":decoded,"pseudocode":if complete {Some(lines)} else {None},"complete":complete,"limitations":"Partial DEX disassembly includes branches and string indices; pseudocode is emitted only for supported methods with instruction-aligned branch labels without exception handlers."});
    if let Some(structured) = structured.filter(|_| complete) {
        body["structured_pseudocode"] = json!(structured);
    }
    Ok(body)
}

pub fn inspect(file: &mut (impl Read + Seek), size: u64, header: &[u8]) -> Result<Value, String> {
    inspect_selected(file, size, header, None)
}

pub(super) fn inspect_selected(file: &mut (impl Read + Seek), size: u64, header: &[u8], query: Option<super::DexQuery<'_>>) -> Result<Value, String> {
    if size > 16 * 1024 * 1024 {
        return Ok(json!({"skipped":"DEX exceeds the 16 MiB code inspection limit"}));
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut bytes = vec![0u8; size as usize];
    file.read_exact(&mut bytes).map_err(|e| format!("Cannot read DEX: {e}"))?;
    if file.read(&mut [0u8; 1]).map_err(|e| e.to_string())? != 0 {
        return Err("DEX file size changed during inspection".into());
    }
    let class_count = u32_at(header, 96)?;
    let classes_offset = u32_at(header, 100)? as usize;
    let selected = match query {
        Some(super::DexQuery::Index(index)) => Some(index),
        _ => None,
    };
    let mut definitions = std::collections::BTreeMap::new();
    let mut member_budget = 262144usize;
    let owner = if let Some(index) = selected {
        if index >= u32_at(header, 88)? { return Err("DEX method index out of bounds".into()); }
        let at = u32_at(header, 92)? as usize + index as usize * 8;
        Some(u32::from(u16_at(&bytes, at)?))
    } else { None };
    let mut methods = Vec::new();
    let mut references = Vec::new();
    let mut references_truncated = false;
    let mut all_decoded = true;
    let mut truncated = class_count > 200;
    let mut owner_seen = false;
    let limit = if query.is_some() { 65536 } else { 200 };
    if query.is_some() && class_count > limit { return Err("Too many DEX classes".into()); }
    for class in 0..class_count.min(limit) {
        let pos = classes_offset + class as usize * 32;
        if let Some(expected) = owner {
            if u32_at(&bytes, pos)? != expected { continue; }
            if owner_seen { return Err("Duplicate DEX class definition".into()); }
            owner_seen = true;
        }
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
        if matches!(query, Some(super::DexQuery::Search(..))) {
            let members = static_fields + instance_fields + direct_methods + virtual_methods;
            member_budget = member_budget.checked_sub(members as usize).ok_or("DEX search member limit exceeded")?;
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
                let access = uleb(&bytes, &mut data)?;
                let code = uleb(&bytes, &mut data)? as usize;
                if query.is_some() {
                    if matches!(query, Some(super::DexQuery::Search(_, start)) if index < start) {
                        continue;
                    }
                    if index >= u32_at(header, 88)? || index > 65535 {
                        return Err("Invalid DEX method index".into());
                    }
                    let at = u32_at(header, 92)? as usize + index as usize * 8;
                    if u32::from(u16_at(&bytes, at)?) != u32_at(&bytes, pos)? || definitions.insert(index, code != 0).is_some() {
                        return Err("Invalid or duplicate DEX method definition".into());
                    }
                    if selected != Some(index) { continue; }
                }
                if methods.len() >= 40 {
                    truncated = true;
                    continue;
                }
                let name = method_name(&bytes, header, index)?;
                let identity = super::dex_refs::resolve(&bytes, header, "method", index);
                let body = if code == 0 {
                    Value::Null
                } else {
                    match instructions_bounded(&bytes, code, if selected.is_some() { SELECTED_INSTRUCTION_LIMIT } else { 64 }) {
                        Ok(body) => body,
                        Err(error) if selected.is_some() => return Err(error),
                        Err(error) => json!({"error":error,"decoded_all":false,"complete":false}),
                    }
                };
                if code != 0 && body["decoded_all"] != true {
                    all_decoded = false;
                }
                if let Some(instructions) = body["instructions"].as_array() {
                    for item in instructions {
                        let Some(kind) = item["reference"]["kind"].as_str() else {
                            continue;
                        };
                        let Some(target_index) = item["reference"]["index"].as_u64() else {
                            continue;
                        };
                        if references.len() >= 128 {
                            references_truncated = true;
                            continue;
                        }
                        let mut reference = json!({"caller_class_index":class,"caller_method_index":index,"caller_method":name,"offset_code_units":item["offset_code_units"],"instruction":item["instruction"],"kind":kind,"target_index":target_index});
                        match super::dex_refs::resolve(&bytes, header, kind, target_index as u32) {
                            Ok(target) => reference["target"] = target,
                            Err(error) => reference["resolution_error"] = json!(error),
                        }
                        references.push(reference);
                    }
                }
                let mut method = json!({"class_index":class,"method_index":index,"name":name,"code":body});
                match identity {
                    Ok(value) => {
                        if selected.is_some() && code != 0 {
                            match structure::parameter_layout(&value, access & 0x8 != 0, u16_at(&bytes, code)?, u16_at(&bytes, code + 2)?) {
                                Ok(layout) => method["parameter_layout"] = layout,
                                Err(error) => method["parameter_layout_error"] = json!(error),
                            }
                        }
                        method["identity"] = value;
                    }
                    Err(error) => method["identity_error"] = json!(error),
                }
                methods.push(method);
            }
        }
    }
    if let Some(super::DexQuery::Search(text, start)) = query {
        let class = text.strip_prefix("class:").map(|name| format!("L{};", name.replace('.', "/")));
        let mut last_owner = None;
        let needle = text.to_lowercase();
        let mut next = None;
        let mut scanned = 0usize;
        let mut matches = Vec::new();
        for (index, has_code) in definitions {
            if matches.len() == 20 || scanned == 4096 {
                next = Some(index);
                break;
            }
            scanned += 1;
            let name = method_name(&bytes, header, index)?;
            if let Some(expected) = &class {
                let at = u32_at(header, 92)? as usize + index as usize * 8;
                let owner = u32::from(u16_at(&bytes, at)?);
                if last_owner.as_ref().is_none_or(|(previous, _)| *previous != owner) {
                    let descriptor = super::dex_refs::type_name(&bytes, header, owner)?;
                    last_owner = Some((owner, descriptor == *expected));
                }
                if last_owner != Some((owner, true)) { continue; }
            } else if needle != "*" && !name.to_lowercase().contains(&needle) { continue; }
            let mut item = json!({"method_index":index,"name":name,"has_code":has_code});
            if let Ok(identity) = super::dex_refs::resolve(&bytes, header, "method", index) {
                item["class"] = identity["class"].clone();
                if identity["prototype"].is_object() {
                    item["prototype"] = identity["prototype"].clone();
                }
            }
            matches.push(item);
        }
        return Ok(json!({"matches":matches,"dex_start":start,"scanned":scanned,"next_dex_start":next}));
    }
    if selected.is_some() {
        for reference in &mut references {
            if reference["kind"] != "method" { continue; }
            if let Some(index) = reference["target_index"].as_u64().and_then(|n| u32::try_from(n).ok()) {
                if let Some(has_code) = definitions.get(&index) {
                    reference["same_class_definition"] = json!({"method_index":index,"has_code":has_code});
                }
            }
        }
        if methods.is_empty() { return Err("No local definition found for this DEX method index".into()); }
        return Ok(json!({"methods":methods,"references":references,"references_truncated":references_truncated,
            "reference_scan_complete":all_decoded && !references_truncated,"scope":"Selected method only"}));
    }
    Ok(
        json!({"methods":methods,"truncated":truncated,"references":references,"references_truncated":references_truncated,"reference_scan_complete":!truncated && !references_truncated && all_decoded,"limitations":"References cover only decoded instructions in the first 200 classes and 40 methods; decoding stops at unsupported instructions. References do not establish dynamic dispatch or complete call graphs. This is not a general Java decompiler."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dex_read_rejects_growth_and_truncation_without_reading_the_tail() {
        let header = [0u8; 112];
        let mut longer = std::io::Cursor::new([0u8; 512]);
        let error = inspect_selected(&mut longer, 112, &header, None).unwrap_err();
        assert!(error.contains("size changed"));
        assert_eq!(longer.position(), 113);
        let mut shorter = std::io::Cursor::new([0u8; 111]);
        assert!(inspect_selected(&mut shorter, 112, &header, None).is_err());
        let mut exact = std::io::Cursor::new(header);
        assert!(inspect_selected(&mut exact, 112, &header, None).is_ok());
    }

    #[test]
    fn traces_decoded_string_method_and_field_to_dex_tables() {
        let mut bytes = vec![0u8; 400];
        bytes[..8].copy_from_slice(b"dex\n035\0");
        for (at, value) in [
            (32, 400u32),
            (36, 112),
            (40, 0x12345678),
            (56, 3),
            (60, 112),
            (64, 1),
            (68, 124),
            (80, 1),
            (84, 144),
            (88, 2),
            (92, 128),
            (96, 1),
            (100, 152),
            (112, 200),
            (116, 220),
            (120, 240),
            (124, 1),
            (132, 0),
            (140, 2),
            (148, 2),
            (176, 184),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[184..192].copy_from_slice(&[0, 0, 1, 0, 0, 1, 0x80, 2]);
        bytes[200..208].copy_from_slice(b"\x06caller\0");
        bytes[220..235].copy_from_slice(b"\x0dLpkg/Example;\0");
        bytes[240..246].copy_from_slice(b"\x04save\0");
        bytes[256..258].copy_from_slice(&2u16.to_le_bytes());
        bytes[268..272].copy_from_slice(&8u32.to_le_bytes());
        for (i, word) in [0x001au16, 2, 0x1071, 1, 0, 0x0060, 0, 0x000e]
            .iter()
            .enumerate()
        {
            bytes[272 + i * 2..274 + i * 2].copy_from_slice(&word.to_le_bytes());
        }
        let header = bytes[..112].to_vec();
        let result = inspect(
            &mut std::io::Cursor::new(&bytes),
            bytes.len() as u64,
            &header,
        )
        .unwrap();
        assert_eq!(result["references"].as_array().unwrap().len(), 3);
        assert_eq!(result["references"][0]["target"]["text"], "save");
        assert_eq!(result["references"][1]["target"]["class"], "Lpkg/Example;");
        assert_eq!(result["references"][1]["target"]["name"], "save");
        assert_eq!(result["references"][2]["kind"], "field");
        assert!(result["methods"][0]["code"]["pseudocode"].is_null());
        let mut calls = bytes.clone();
        for (at, value) in [(72, 1u32), (76, 320), (328, 336), (336, 1), (268, 5)] {
            calls[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        calls[262] = 0;
        calls[260] = 2;
        calls[272..282].copy_from_slice(&[0x71, 0x10, 1, 0, 1, 0, 0x0c, 0, 0x11, 0]);
        let report = instructions(&calls, 256).unwrap();
        assert_eq!(report["pseudocode"][0], r#"result = invoke-static method@1["Lpkg/Example;", "save"](v1);"#);
        assert_eq!(report["pseudocode"][1], "v0 = result;");
        calls[272..278].copy_from_slice(&[0x74, 2, 1, 0, 0, 0]);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("calls.dex"), &calls).unwrap();
        let request = crate::actions::rea_initial_action("@rea /workspace/calls.dex llamadas").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &request);
        assert!(ok && output.contains("this=v0, v1") && output.contains("v0 = result;"), "{output}");
        calls[278] = 0x0a;
        assert!(instructions(&calls, 256).unwrap()["pseudocode"].is_null());
        calls[278] = 0x0c;
        calls[273] = 1;
        assert!(instructions(&calls, 256).unwrap()["pseudocode"].is_null());
        calls[56] = 4;
        calls[60..64].copy_from_slice(&352u32.to_le_bytes());
        calls.copy_within(112..124, 352);
        calls[364..368].copy_from_slice(&380u32.to_le_bytes());
        calls[380..383].copy_from_slice(b"\x01J\0");
        calls[64] = 2;
        calls[68..72].copy_from_slice(&368u32.to_le_bytes());
        calls[368] = 1;
        calls[372] = 3;
        calls[324] = 1;
        calls[340] = 1;
        calls[272..282].copy_from_slice(&[0x71, 0x20, 1, 0, 0x10, 0, 0x0b, 0, 0x0e, 0]);
        let wide = instructions(&calls, 256).unwrap();
        assert!(wide["pseudocode"][0].as_str().unwrap().contains("wide(v0, v1)"));
        assert_eq!(wide["pseudocode"][1], "wide(v0, v1) = result;");
        calls[279] = 1;
        assert!(instructions(&calls, 256).unwrap()["pseudocode"].is_null());
        calls[279] = 0;
        calls[276] = 0;
        assert!(instructions(&calls, 256).unwrap()["pseudocode"].is_null());
        let mut notes = bytes.clone();
        notes[268] = 7;
        for (i, word) in [0x001au16, 2, 0x105b, 0, 0x1054, 0, 0x0011].iter().enumerate() {
            notes[272 + 2*i..274 + 2*i].copy_from_slice(&word.to_le_bytes());
        }
        let statements = instructions(&notes, 256).unwrap();
        assert_eq!(statements["pseudocode"], json!([
            r#"v0 = "save";"#, r#"v1["Lpkg/Example;", "save"] = v0;"#,
            r#"v0 = v1["Lpkg/Example;", "save"];"#, "return v0;"
        ]));
        notes[276] = 0x59;
        assert!(instructions(&notes, 256).unwrap()["pseudocode"].is_null());
        notes[276..278].copy_from_slice(&[0x69, 0]);
        notes[280..282].copy_from_slice(&[0x62, 0]);
        let sample = tempfile::tempdir().unwrap();
        std::fs::write(sample.path().join("notes.dex"), &notes).unwrap();
        let request = crate::actions::rea_initial_action("@rea /workspace/notes.dex guardar").unwrap();
        let (ok, output) = crate::flow::run_step(sample.path(), &request);
        assert!(ok && output.contains("static[") && output.contains("field@0") && output.contains("string@2"), "{output}");
        notes[268] = 4;
        notes[272..280].copy_from_slice(&[0x1b, 0, 2, 0, 0, 0, 0x11, 0]);
        notes[240..246].copy_from_slice(b"\x04a\"b\n\0");
        let jumbo = instructions(&notes, 256).unwrap();
        assert_eq!(jumbo["pseudocode"][0], r#"v0 = "a\"b\n";"#);
        notes[276] = 1;
        assert!(instructions(&notes, 256).unwrap()["pseudocode"].is_null());
        let mut guarded = bytes.clone();
        guarded[262] = 1;
        guarded[268] = 7;
        guarded[282..286].copy_from_slice(&[0x0d, 0, 0x0e, 0]);
        guarded[286..288].fill(0);
        guarded[288..301].copy_from_slice(&[0,0,0,0,5,0,1,0,1,0x7f,0,5,5]);
        let read = |data: &[u8]| {
            let report = inspect(&mut std::io::Cursor::new(data), data.len() as u64, &header).unwrap();
            report["methods"][0]["code"].clone()
        };
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("notes.dex"), &guarded).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/notes.dex analiza errores").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("catch_all") && output.contains("move-exception"), "{output}");
        let body = read(&guarded);
        let table = &body["exceptions"];
        assert_eq!(table["instruction_boundaries_checked"], true);
        assert_eq!(table["ranges"][0]["end_exclusive_code_units"], 5);
        assert_eq!(table["handlers"][0]["clauses"][0]["descriptor"], "Lpkg/Example;");
        assert_eq!(table["handlers"][0]["clauses"][1]["catch_all"], true);
        assert!(body["pseudocode"].is_null());
        let mut typed = guarded.clone();
        for (i, word) in [0x0094u16, 0x0100, 0, 0, 0x000f, 0x010d, 0x0127].iter().enumerate() {
            typed[272 + 2*i..274 + 2*i].copy_from_slice(&word.to_le_bytes());
        }
        typed[292] = 2;
        let structured = read(&typed);
        let lines = structured["pseudocode"].as_array().unwrap();
        assert_eq!(lines[3], r#"catch ("Lpkg/Example;" caught_exception) {"#);
        assert_eq!(lines[7], "catch (* caught_exception) {");
        std::fs::write(project.path().join("notes.dex"), &typed).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("dex::rem_int") && output.contains("throw v1;"), "{output}");
        for (i, word) in [0x0093u16, 0x0100, 0x0428, 0x010d, 0x0012, 0x0128, 0x000f].iter().enumerate() {
            typed[272 + 2*i..274 + 2*i].copy_from_slice(&word.to_le_bytes());
        }
        typed[299..301].fill(3);
        std::fs::write(project.path().join("notes.dex"), &typed).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("goto L6;"), "{output}");
        let catch_start = output.find("protect [L0, L2) catch").unwrap();
        let catch_all = output.find("protect [L0, L2) catch * -> L3;").unwrap();
        assert!(catch_start < catch_all && output[catch_start..catch_all].contains("Lpkg/Example;"));
        for (at, value) in [(286, 1), (292, 3), (294, 2), (299, 1), (300, 7)] {
            let mut bad = guarded.clone();
            bad[at] = value;
            assert!(read(&bad)["exceptions_error"].is_string(), "{at}");
        }

        bytes[200..208].copy_from_slice(b"\x05llam\xc3\xa1\0");
        bytes[240..247].copy_from_slice(b"\x04caf\xc3\xa9\0");
        let unicode = inspect(
            &mut std::io::Cursor::new(&bytes),
            bytes.len() as u64,
            &header,
        )
        .unwrap();
        assert_eq!(unicode["methods"][0]["name"], "llamá");
        assert_eq!(unicode["references"][0]["target"]["text"], "café");
        assert_eq!(unicode["references"][1]["target"]["name"], "café");
        bytes[272..274].copy_from_slice(&0x0022u16.to_le_bytes());
        bytes[274..276].copy_from_slice(&0u16.to_le_bytes());
        let object = inspect(&mut std::io::Cursor::new(&bytes), bytes.len() as u64, &header).unwrap();
        assert_eq!(object["references"][0]["kind"], "type");
        assert_eq!(object["references"][0]["target"]["descriptor"], "Lpkg/Example;");
        assert_eq!(object["references"][0]["instruction"], "new-instance v0, type@0");
        bytes[278..280].copy_from_slice(&99u16.to_le_bytes());
        let bad = inspect(
            &mut std::io::Cursor::new(&bytes),
            bytes.len() as u64,
            &header,
        )
        .unwrap();
        assert!(bad["references"][1]["resolution_error"]
            .as_str()
            .unwrap()
            .contains("out of bounds"));
    }

    #[test]
    fn filled_arrays_produce_an_object_result_in_both_encodings() {
        for words in [
            vec![0x2024u16,7,0x0010,0x000c,0x0011],
            vec![0x0225u16,7,0,0x000c,0x0011],
        ] {
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {bytes.extend(word.to_le_bytes());}
            let code = instructions(&bytes,0).unwrap();
            assert_eq!(code["complete"],true);
            assert_eq!(code["pseudocode"],json!([
                "result = dex::filled_new_array(type@7, [v0, v1]);","v0 = result;","return v0;"
            ]));
            bytes[22] = 0x0a;
            assert_eq!(instructions(&bytes,0).unwrap()["complete"],false);
        }
    }

    #[test]
    fn new_instances_keep_allocation_separate_from_constructor_calls() {
        let mut bytes = vec![0u8;22];
        bytes[..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        for (at,word) in [(16,0x0022u16),(18,7),(20,0x0011)] {
            bytes[at..at+2].copy_from_slice(&word.to_le_bytes());
        }
        let code = instructions(&bytes,0).unwrap();
        assert_eq!(code["complete"],true);
        assert_eq!(code["pseudocode"],json!(["v0 = dex::new_instance(type@7);","return v0;"]));
        assert_eq!(code["instructions"][0]["reference"]["index"],7);
        bytes[17] = 1;
        assert!(instructions(&bytes,0).is_err());
    }

    #[test]
    fn new_arrays_preserve_length_register_and_type_reference() {
        let mut bytes = vec![0u8;22];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        for (at,word) in [(16,0x1023u16),(18,7),(20,0x0011)] {
            bytes[at..at+2].copy_from_slice(&word.to_le_bytes());
        }
        let code = instructions(&bytes,0).unwrap();
        assert_eq!(code["complete"],true);
        assert_eq!(code["pseudocode"],json!(["v0 = dex::new_array(type@7, v1);","return v0;"]));
        assert_eq!(code["instructions"][0]["reference"]["kind"],"type");
        for invalid in [0x20u8,0x12] {
            bytes[17] = invalid;
            assert!(instructions(&bytes,0).is_err());
        }
    }

    #[test]
    fn type_checks_preserve_symbolic_type_indices() {
        for (word, expected) in [
            (0x001cu16,"v0 = dex::const_class(type@7);"),
            (0x001f,"dex::check_cast(v0, type@7);"),
            (0x1020,"v0 = dex::instance_of(v1, type@7);"),
        ] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            for (at,value) in [(16,word),(18,7),(20,0x000e)] {
                bytes[at..at+2].copy_from_slice(&value.to_le_bytes());
            }
            let code = instructions(&bytes,0).unwrap();
            assert_eq!(code["complete"],true);
            assert_eq!(code["pseudocode"][0],expected);
            assert_eq!(code["instructions"][0]["reference"]["index"],7);
            bytes[17] = if word == 0x1020 {0x20} else {2};
            assert!(instructions(&bytes,0).is_err());
        }
    }

    #[test]
    fn monitor_operations_preserve_explicit_lock_actions() {
        let mut bytes = vec![0u8;22];
        bytes[..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        for (at, word) in [(16,0x001du16),(18,0x001e),(20,0x000e)] {
            bytes[at..at+2].copy_from_slice(&word.to_le_bytes());
        }
        let code = instructions(&bytes,0).unwrap();
        assert_eq!(code["complete"],true);
        assert_eq!(code["pseudocode"],json!(["dex::monitor_enter(v0);","dex::monitor_exit(v0);","return;"]));
        assert_eq!(code["synchronization"]["operations"],json!([
            {"operation":"monitor-enter","register":"v0","offset_code_units":0},
            {"operation":"monitor-exit","register":"v0","offset_code_units":1}
        ]));
        assert!(code["synchronization"]["scope"].as_str().unwrap().contains("unverified"));
        for at in [17,19] {
            let mut invalid = bytes.clone();
            invalid[at] = 1;
            assert!(instructions(&invalid,0).is_err());
        }
    }

    #[test]
    fn selected_method_budget_reads_past_overview_without_removing_bounds() {
        for count in [100usize,1025] {
            let mut bytes = vec![0u8;16 + count*2];
            bytes[12..16].copy_from_slice(&(count as u32).to_le_bytes());
            let end = bytes.len();
            bytes[end-2..].copy_from_slice(&0x000eu16.to_le_bytes());
            let overview = instructions(&bytes,0).unwrap();
            assert_eq!(overview["decoded_code_units"],64);
            let selected = instructions_bounded(&bytes,0,1024).unwrap();
            assert_eq!(selected["instruction_limit"],1024);
            assert_eq!(selected["decoded_all"],count <= 1024);
            assert_eq!(selected["decoded_code_units"],count.min(1024));
            if count <= 1024 { assert_eq!(selected["complete"],true); }
        }
    }

    #[test]
    fn instruction_coverage_distinguishes_limits_from_unsupported_opcodes() {
        for (words, expected, reached) in [
            (vec![0x000eu16], "end", 1),
            (vec![0x00ff], "unsupported_instruction", 0),
            ({let mut words = vec![0u16;64];words.push(0x000e);words}, "instruction_limit", 64),
        ] {
            let mut bytes = vec![0u8;16];
            bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {bytes.extend(word.to_le_bytes());}
            let code = instructions(&bytes,0).unwrap();
            assert_eq!(code["stop_reason"],expected);
            assert_eq!(code["decoded_code_units"],reached);
            assert_eq!(code["decoded_all"],expected == "end");
        }
    }

    #[test]
    fn from16_moves_report_invalid_registers_explicitly() {
        for opcode in [0x02u16,0x08] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&514u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&513u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes,0).unwrap();
            assert_eq!(code["complete"],true);
            assert_eq!(code["pseudocode"][0],"v0 = v513;");
            bytes[18..20].copy_from_slice(&514u16.to_le_bytes());
            assert!(instructions(&bytes,0).unwrap_err().contains("move/from16"));
            bytes[18..20].copy_from_slice(&1u16.to_le_bytes());
            bytes[..2].copy_from_slice(&1u16.to_le_bytes());
            assert!(instructions(&bytes,0).is_err());
        }
    }

    #[test]
    fn code_headers_reject_impossible_incoming_register_counts_and_offsets() {
        let mut bytes = vec![0u8;18];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[2..4].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&1u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x000eu16.to_le_bytes());
        assert_eq!(instructions(&bytes,0).unwrap()["complete"],true);
        bytes[2..4].copy_from_slice(&3u16.to_le_bytes());
        assert!(instructions(&bytes,0).unwrap_err().contains("incoming"));
        for offset in [usize::MAX,usize::MAX-15,bytes.len(),bytes.len()-15] {
            assert!(instructions(&bytes,offset).is_err());
        }
    }

    #[test]
    fn floating_arithmetic_covers_all_twenty_forms_and_register_widths() {
        for opcode in (0xa6u16..=0xaf).chain(0xc6..=0xcf) {
            let two = opcode >= 0xc6;
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&6u16.to_le_bytes());
            let words = if two {vec![opcode | 0x2000,0x000e]} else {vec![opcode,0x0402,0x000e]};
            bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {bytes.extend(word.to_le_bytes());}
            let code = instructions(&bytes,0).unwrap();
            assert_eq!(code["complete"],true);
            let double = if two {opcode >= 0xcb} else {opcode >= 0xab};
            assert!(code["pseudocode"][0].as_str().unwrap().contains(if double {"f64::from_bits"} else {"f32::from_bits"}));
            bytes[if two {17} else {19}] = if two {0x60} else {6};
            assert!(instructions(&bytes,0).is_err());
        }
    }

    #[test]
    fn floating_comparisons_preserve_nan_bias_and_wide_operands() {
        for opcode in 0x2du16..=0x30 {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&5u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0301u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x000fu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            let line = code["pseudocode"][0].as_str().unwrap();
            assert!(line.contains(if matches!(opcode,0x2d|0x2f) { "nan_result = -1" } else { "nan_result = 1" }));
            assert!(line.contains(if opcode >= 0x2f { "f64::from_bits" } else { "f32::from_bits" }));
            bytes[19] = if opcode >= 0x2f {4} else {5};
            assert!(instructions(&bytes, 0).is_err());
        }
    }

    #[test]
    fn floating_negation_preserves_bit_patterns_and_operand_widths() {
        for (opcode, expected) in [
            (0x207fu16, "v0 = (v2 as u32) ^ 0x80000000;"),
            (0x2080, "wide(v0, v1) = (wide(v2, v3) as u64) ^ 0x8000000000000000;"),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&4u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], expected);
            bytes[17] = if opcode == 0x2080 { 0x30 } else { 0x40 };
            assert!(instructions(&bytes, 0).is_err());
        }
        for bits in [0u32,0x80000000,0x7f800000,0x7fc12345] {
            assert_eq!((bits ^ 0x80000000) ^ 0x80000000, bits);
        }
    }

    #[test]
    fn floating_to_integer_conversions_keep_source_bit_interpretation() {
        for opcode in [0x87u16,0x88,0x8a,0x8b] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&4u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&(opcode | 0x2000).to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            let line = code["pseudocode"][0].as_str().unwrap();
            assert!(line.contains(if opcode >= 0x8a { "f64::from_bits" } else { "f32::from_bits" }));
            assert!(line.ends_with(if matches!(opcode,0x88|0x8b) { "as i64;" } else { "as i32;" }));
            bytes[17] = 0x40;
            assert!(instructions(&bytes, 0).is_err());
        }
        assert_eq!(f64::NAN as i64, 0);
        assert_eq!(f64::INFINITY as i64, i64::MAX);
        assert_eq!(f64::NEG_INFINITY as i32, i32::MIN);
        assert_eq!(-1.9f64 as i32, -1);
    }

    #[test]
    fn floating_precision_conversions_reinterpret_register_bits() {
        for (opcode, expected) in [
            (0x2089u16, "wide(v0, v1) = (f32::from_bits(v2 as u32) as f64).to_bits();"),
            (0x108c, "v0 = (f64::from_bits(wide(v1, v2) as u64) as f32).to_bits();"),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&3u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], expected);
            for operand in [0x30u8, if opcode == 0x2089 { 0x22 } else { 0x20 }] {
                bytes[17] = operand;
                assert!(instructions(&bytes, 0).is_err());
            }
        }
    }

    #[test]
    fn long_to_float_conversions_validate_source_and_destination_widths() {
        for (opcode, expected) in [
            (0x2085u16, "v0 = ((wide(v2, v3) as i64) as f32).to_bits();"),
            (0x2086, "wide(v0, v1) = ((wide(v2, v3) as i64) as f64).to_bits();"),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&4u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], expected);
            bytes[17] = 0x30;
            assert!(instructions(&bytes, 0).is_err());
            bytes[17] = 0x23;
            assert_eq!(instructions(&bytes, 0).is_err(), opcode == 0x2086);
        }
    }

    #[test]
    fn integer_to_float_conversions_keep_register_bit_representation() {
        for (opcode, expected) in [
            (0x2082u16, "v0 = ((v2 as i32) as f32).to_bits();"),
            (0x2083, "wide(v0, v1) = ((v2 as i32) as f64).to_bits();"),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&3u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], expected);
            bytes[17] = if opcode == 0x2083 { 0x22 } else { 0x30 };
            assert!(instructions(&bytes, 0).is_err());
        }
    }

    #[test]
    fn literal_short_arithmetic_preserves_signed_boundaries_and_checks_registers() {
        for opcode in 0xd0u16..=0xd7 {
            for literal in [i16::MIN, -1, 0, i16::MAX] {
                let mut bytes = vec![0u8;22];
                bytes[..2].copy_from_slice(&2u16.to_le_bytes());
                bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
                bytes[16..18].copy_from_slice(&(opcode | 0x1000).to_le_bytes());
                bytes[18..20].copy_from_slice(&literal.to_le_bytes());
                bytes[20..22].copy_from_slice(&0x000fu16.to_le_bytes());
                let code = instructions(&bytes, 0).unwrap();
                assert_eq!(code["complete"], true);
                assert!(code["pseudocode"][0].as_str().unwrap().contains(&literal.to_string()));
                if opcode == 0xd1 {
                    assert_eq!(code["pseudocode"][0], format!("v0 = i32::wrapping_sub({literal}, v1);"));
                }
                for registers in [0x20u8,0x12] {
                    bytes[17] = registers;
                    assert!(instructions(&bytes, 0).is_err());
                }
            }
        }
    }

    #[test]
    fn literal_byte_arithmetic_covers_all_variants_and_signed_literals() {
        for opcode in 0xd8u16..=0xe2 {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0xff01u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x000fu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert!(code["pseudocode"][0].as_str().unwrap().contains("-1"));
            if opcode == 0xd9 { assert_eq!(code["pseudocode"][0], "v0 = i32::wrapping_sub(-1, v1);"); }
            if opcode >= 0xe0 { assert!(code["pseudocode"][0].as_str().unwrap().contains("& 31")); }
            bytes[18] = 2;
            assert_eq!(instructions(&bytes, 0).unwrap()["complete"], false);
        }
    }

    #[test]
    fn integer_two_address_division_and_remainder_use_dex_semantics() {
        for (opcode, operation) in [(0x10b3u16,"div_int"),(0x10b4,"rem_int")] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000fu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], format!("v0 = dex::{operation}(v0, v1);"));
            for operands in [0x20u8,0x12] {
                bytes[17] = operands;
                let invalid = instructions(&bytes, 0).unwrap();
                assert_eq!(invalid["complete"], false);
                assert!(invalid["pseudocode"].is_null());
            }
        }
    }

    #[test]
    fn integer_shifts_cover_both_encodings_and_mask_distance() {
        for opcode in (0x98u16..=0x9a).chain(0xb8..=0xba) {
            let two_address = opcode >= 0xb8;
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&3u16.to_le_bytes());
            let words = if two_address { vec![opcode | 0x2000, 0x000f] }
                else { vec![opcode, 0x0201, 0x000f] };
            bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words { bytes.extend(word.to_le_bytes()); }
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert!(code["pseudocode"][0].as_str().unwrap().contains("(v2 as u32) & 31"));
            bytes[if two_address {17} else {19}] = if two_address {0x30} else {3};
            assert!(instructions(&bytes, 0).is_err());
        }
    }

    #[test]
    fn long_two_address_variants_preserve_destination_and_operand_widths() {
        for opcode in 0xbbu16..=0xc5 {
            let mut bytes = vec![0u8;20];
            let count = if opcode >= 0xc3 { 3u16 } else { 4 };
            bytes[..2].copy_from_slice(&count.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&(opcode | 0x2000).to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert!(code["pseudocode"][0].as_str().unwrap().starts_with("wide(v0, v1) = "));
            assert!(code["instructions"][0]["instruction"].as_str().unwrap().contains("/2addr"));
            for operand in [0x01u8 | ((count as u8) << 4), 0x20 | (count as u8 - 1)] {
                bytes[17] = operand;
                assert!(instructions(&bytes, 0).is_err());
            }
        }
    }

    #[test]
    fn long_division_and_remainder_preserve_dex_operation_identity() {
        for (opcode, operation) in [(0x9eu16, "div_long"), (0x9f, "rem_long")] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&6u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0402u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], format!("wide(v0, v1) = dex::{operation}(wide(v2, v3), wide(v4, v5));"));
            for offset in [17,18,19] {
                let mut invalid = bytes.clone();
                invalid[offset] = 5;
                assert!(instructions(&invalid, 0).is_err());
            }
        }
    }

    #[test]
    fn long_shifts_use_a_single_distance_register_and_mask_to_six_bits() {
        for (opcode, name) in [(0xa3u16,"shl-long"),(0xa4,"shr-long"),(0xa5,"ushr-long")] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&5u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0402u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["instructions"][0]["instruction"], format!("{name} v0, v2, v4"));
            assert!(code["pseudocode"][0].as_str().unwrap().contains("(v4 as u32) & 63"));
            for (offset, value) in [(17,4u8),(18,4),(19,5)] {
                let mut invalid = bytes.clone();
                invalid[offset] = value;
                assert!(instructions(&invalid, 0).is_err());
            }
        }
    }

    #[test]
    fn long_bitwise_operations_validate_all_pairs() {
        for (opcode, operator) in [(0xa0u16,"&"),(0xa1,"|"),(0xa2,"^")] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&6u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0402u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], format!("wide(v0, v1) = wide(v2, v3) {operator} wide(v4, v5);"));
            for offset in [17,18,19] {
                let mut invalid = bytes.clone();
                invalid[offset] = 5;
                assert!(instructions(&invalid, 0).is_err());
            }
        }
    }

    #[test]
    fn long_arithmetic_preserves_wrapping_operations_and_validates_pairs() {
        for (opcode, operation) in [(0x9bu16,"wrapping_add"),(0x9c,"wrapping_sub"),(0x9d,"wrapping_mul")] {
            let mut bytes = vec![0u8;22];
            bytes[..2].copy_from_slice(&6u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0402u16.to_le_bytes());
            bytes[20..22].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], format!("wide(v0, v1) = i64::{operation}(wide(v2, v3), wide(v4, v5));"));
            for offset in [17,18,19] {
                let mut invalid = bytes.clone();
                invalid[offset] = 5;
                assert!(instructions(&invalid, 0).is_err());
            }
        }
    }

    #[test]
    fn long_unary_operations_validate_both_register_pairs() {
        for (opcode, expression) in [
            (0x207du16, "wide(v0, v1) = i64::wrapping_neg(wide(v2, v3));"),
            (0x207e, "wide(v0, v1) = !wide(v2, v3);"),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&4u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["pseudocode"][0], expression);
            assert_eq!(code["complete"], true);
            for operand in [0x30u8, 0x23] {
                bytes[17] = operand;
                assert!(instructions(&bytes, 0).is_err());
            }
        }
    }

    #[test]
    fn integer_width_conversions_validate_the_wide_side() {
        for (opcode, expected, invalid_registers) in [
            (0x2181u16, "wide(v1, v2) = (v2 as i32) as i64;", 2u16),
            (0x1084, "v0 = wide(v1, v2) as i32;", 2),
        ] {
            let mut bytes = vec![0u8;20];
            bytes[..2].copy_from_slice(&3u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            bytes[18..20].copy_from_slice(&0x000eu16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["pseudocode"][0], expected);
            assert_eq!(code["complete"], true);
            bytes[..2].copy_from_slice(&invalid_registers.to_le_bytes());
            assert!(instructions(&bytes, 0).is_err());
        }
    }

    #[test]
    fn long_comparison_validates_both_wide_operands_and_scalar_result() {
        let mut bytes = vec![0u8;22];
        bytes[..2].copy_from_slice(&5u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        for (offset, word) in [(16,0x0031u16),(18,0x0301),(20,0x000f)] {
            bytes[offset..offset+2].copy_from_slice(&word.to_le_bytes());
        }
        let code = instructions(&bytes, 0).unwrap();
        assert_eq!(code["complete"], true);
        assert_eq!(code["pseudocode"][0], "v0 = compare_i64(wide(v1, v2), wide(v3, v4));");
        for (offset, value) in [(17,5u8),(18,4),(19,4)] {
            let mut invalid = bytes.clone();
            invalid[offset] = value;
            assert!(instructions(&invalid, 0).is_err());
        }
    }

    #[test]
    fn full_width_moves_preserve_large_indices_and_validate_reserved_bits() {
        for opcode in [0x03u16, 0x09] {
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&514u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
            for word in [opcode, 512, 513, 0x000e] { bytes.extend(word.to_le_bytes()); }
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["pseudocode"][0], "v512 = v513;");
            assert_eq!(code["complete"], true);
            for at in [18, 20] {
                let mut invalid = bytes.clone();
                invalid[at..at+2].copy_from_slice(&514u16.to_le_bytes());
                assert!(instructions(&invalid, 0).is_err());
            }
            bytes[17] = 1;
            assert!(instructions(&bytes, 0).unwrap_err().contains("reserved"));
        }
    }

    #[test]
    fn wide_move_full_encoding_rejects_reserved_bits_and_truncated_operands() {
        let mut bytes = vec![0u8;24];
        bytes[..2].copy_from_slice(&4u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
        for (at,word) in [(16,0x0006u16),(18,0),(20,2),(22,0x0010)] {
            bytes[at..at+2].copy_from_slice(&word.to_le_bytes());
        }
        assert_eq!(instructions(&bytes,0).unwrap()["complete"],true);
        bytes[17] = 1;
        assert!(instructions(&bytes,0).unwrap_err().contains("reserved"));
        bytes[17] = 0;
        bytes.truncate(20);
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert!(instructions(&bytes,0).unwrap_err().contains("Truncated"));
    }

    #[test]
    fn wide_moves_support_all_encodings_and_overlapping_pairs() {
        for words in [vec![0x1004u16], vec![0x0005, 1], vec![0x0006, 0, 1]] {
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&3u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&((words.len() + 1) as u32).to_le_bytes());
            for word in &words { bytes.extend(word.to_le_bytes()); }
            bytes.extend(0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["complete"], true);
            assert_eq!(code["pseudocode"][0], "wide(v0, v1) = wide(v1, v2);");
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            assert!(instructions(&bytes, 0).unwrap_err().contains("pair"));
        }
    }

    #[test]
    fn wide_return_requires_a_complete_pair_and_terminal_control_flow() {
        let mut bytes = vec![0u8;18];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&1u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x0010u16.to_le_bytes());
        assert_eq!(instructions(&bytes, 0).unwrap()["pseudocode"], json!(["return wide(v0, v1);"]));
        bytes[17] = 1;
        assert!(instructions(&bytes, 0).unwrap_err().contains("pair"));
        bytes[17] = 0;
        bytes.extend(0x000eu16.to_le_bytes());
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(instructions(&bytes, 0).unwrap()["complete"], false);
    }

    #[test]
    fn wide_constants_preserve_bits_and_reject_missing_register_pairs() {
        for (opcode, words, expected) in [
            (0x16u16, vec![0xffffu16], "ffffffffffffffff"),
            (0x17, vec![0, 0x8000], "ffffffff80000000"),
            (0x18, vec![0x3210, 0x7654, 0xba98, 0xfedc], "fedcba9876543210"),
            (0x19, vec![0x8000], "8000000000000000"),
        ] {
            let mut bytes = vec![0u8;16];
            bytes[..2].copy_from_slice(&2u16.to_le_bytes());
            bytes[12..16].copy_from_slice(&((words.len()+2) as u32).to_le_bytes());
            bytes.extend(opcode.to_le_bytes());
            for word in words { bytes.extend(word.to_le_bytes()); }
            bytes.extend(0x0010u16.to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["pseudocode"][0], format!("wide(v0, v1) = 0x{expected};"));
            assert_eq!(code["pseudocode"][1], "return wide(v0, v1);");
            bytes[17] = 1;
            assert!(instructions(&bytes, 0).unwrap_err().contains("pair"));
        }
    }

    #[test]
    fn unary_integer_operations_reject_registers_outside_the_method() {
        let mut bytes = vec![0u8;20];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x000fu16.to_le_bytes());
        for (opcode, expected) in [(0x7bu16, "v0 = i32::wrapping_neg(v1);"), (0x7c, "v0 = !v1;")] {
            bytes[16..18].copy_from_slice(&(opcode | 0x1000).to_le_bytes());
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["pseudocode"][0], expected);
            for invalid in [opcode | 0x2000, opcode | 0x1200] {
                bytes[16..18].copy_from_slice(&invalid.to_le_bytes());
                assert!(instructions(&bytes, 0).unwrap_err().contains("unary register"));
            }
        }
    }

    #[test]
    fn reconstructs_narrow_integer_conversions_with_signed_and_unsigned_casts() {
        let mut bytes = vec![0u8;20];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x000fu16.to_le_bytes());
        for (opcode, cast) in [(0x8du16, "i8"), (0x8e, "u16"), (0x8f, "i16")] {
            bytes[16..18].copy_from_slice(&(opcode | 0x1000).to_le_bytes());
            let result = instructions(&bytes, 0).unwrap();
            assert_eq!(result["pseudocode"][0], format!("v0 = (v1 as {cast}) as i32;"));
            assert_eq!(result["complete"], true);
            for invalid in [opcode | 0x2000, opcode | 0x1200] {
                bytes[16..18].copy_from_slice(&invalid.to_le_bytes());
                assert!(instructions(&bytes, 0).is_err());
            }
        }
    }

    #[test]
    fn reconstructs_methods_ending_in_throw_and_preserves_invalid_register_checks() {
        let mut bytes = vec![0u8;18];
        bytes[..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&1u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x0027u16.to_le_bytes());
        let code = instructions(&bytes, 0).unwrap();
        assert_eq!(code["complete"], true);
        assert_eq!(code["pseudocode"], json!(["throw v0;"]));
        assert!(instructions(&bytes[..17], 0).is_err());
        bytes[16..18].copy_from_slice(&0x0127u16.to_le_bytes());
        assert!(instructions(&bytes, 0).is_err());
    }

    #[test]
    fn reconstructs_typed_array_operations_without_losing_opcode_type() {
        let mut bytes = vec![0u8; 22];
        bytes[..2].copy_from_slice(&3u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x0201u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x000eu16.to_le_bytes());
        for (index, kind) in ["boolean", "byte", "char", "short"].iter().enumerate() {
            for store in [false, true] {
                let opcode = 0x47 + index as u16 + if store { 7 } else { 0 };
                bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
                let code = instructions(&bytes, 0).unwrap();
                let expected = if store { format!("array_put_{kind}(v1, v2, v0);") }
                    else { format!("v0 = array_get_{kind}(v1, v2);") };
                assert_eq!(code["pseudocode"][0], expected);
                assert_eq!(code["complete"], true);
                for offset in [17, 18, 19] {
                    let mut invalid = bytes.clone();
                    invalid[offset] = 3;
                    assert!(instructions(&invalid, 0).is_err());
                }
            }
        }
    }

    #[test]
    fn reconstructs_wide_array_values_and_rejects_incomplete_pairs() {
        let mut bytes = vec![0u8; 22];
        bytes[..2].copy_from_slice(&4u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&3u32.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x0302u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x000eu16.to_le_bytes());
        for (opcode, expected) in [
            (0x45u16, "wide(v0, v1) = v2[v3];"),
            (0x4c, "v2[v3] = wide(v0, v1);"),
        ] {
            bytes[16..18].copy_from_slice(&opcode.to_le_bytes());
            let result = instructions(&bytes, 0).unwrap();
            assert_eq!(result["pseudocode"][0], expected);
            assert_eq!(result["complete"], true);
            bytes[16..18].copy_from_slice(&(opcode | 0x0300).to_le_bytes());
            assert!(instructions(&bytes, 0).unwrap_err().contains("pair"));
        }
    }

    #[test]
    fn reconstructs_array_length_and_checks_both_registers() {
        let mut bytes = vec![0u8; 20];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&2u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x1021u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x000fu16.to_le_bytes());
        let code = instructions(&bytes, 0).unwrap();
        assert_eq!(code["complete"], true);
        assert_eq!(code["pseudocode"], json!(["v0 = v1.length;", "return v0;"]));
        for bad in [0x2021u16, 0x1221] {
            bytes[16..18].copy_from_slice(&bad.to_le_bytes());
            assert!(instructions(&bytes, 0).is_err());
        }
    }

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
    fn reconstructs_object_and_array_operations_with_symbolic_types() {
        let words = [0x0022u16, 3, 0x1023, 4, 0x2024, 4, 0x0010, 0x000c, 0x000e];
        let mut bytes = vec![0u8; 16 + words.len() * 2];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
        for (i, word) in words.iter().enumerate() { bytes[16 + i * 2..18 + i * 2].copy_from_slice(&word.to_le_bytes()); }
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["instructions"][0]["instruction"], "new-instance v0, type@3");
        assert_eq!(result["instructions"][1]["instruction"], "new-array v0, v1, type@4");
        assert_eq!(result["instructions"][2]["instruction"], "filled-new-array {v0, v1}, type@4");
        assert_eq!(result["instructions"][2]["reference"]["kind"], "type");
        assert_eq!(result["complete"],true);
        assert_eq!(result["pseudocode"].as_array().unwrap().len(),5);
        bytes[17] = 2;
        assert!(instructions(&bytes, 0).unwrap_err().contains("register"));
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
    #[test]
    fn reconstructs_conditional_branches_and_checks_destinations() {
        let mut bytes = vec![0u8; 24];
        bytes[..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x0038u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&3u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x1012u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["instructions"][0]["instruction"], "if-eq v0, 0, 3");
        assert_eq!(result["pseudocode"], json!(["if (v0 == 0) goto L3;", "v0 = 1;", "L3:", "return v0;"]));
        bytes[17] = 1;
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
        bytes[17] = 0;
        bytes[18..20].copy_from_slice(&1u16.to_le_bytes());
        assert!(instructions(&bytes, 0).is_err());
        bytes[18..20].copy_from_slice(&8u16.to_le_bytes());
        assert!(instructions(&bytes, 0).is_err());
    }

    #[test]
    fn selected_methods_reconstruct_simple_regions_and_keep_branch_evidence() {
        let selected = |words: &[u16]| {
            let mut bytes = vec![0u8; 16];
            bytes[0] = 1;
            bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
            bytes.extend(words.iter().flat_map(|word| word.to_le_bytes()));
            instructions_bounded(&bytes, 0, SELECTED_INSTRUCTION_LIMIT).unwrap()
        };
        let if_only = selected(&[0x0038, 3, 0x1012, 0x000f]);
        assert_eq!(if_only["structured_pseudocode"], json!([
            "if (!(v0 == 0)) {", "    v0 = 1;", "}", "return v0;"
        ]));
        assert_eq!(if_only["pseudocode"][0], "if (v0 == 0) goto L3;");
        let diamond = selected(&[0x0038, 4, 0x1012, 0x0228, 0x2012, 0x000f]);
        assert_eq!(diamond["structured_pseudocode"], json!([
            "if (v0 == 0) {", "    v0 = 2;", "} else {", "    v0 = 1;", "}", "return v0;"
        ]));
        let loop_body = selected(&[0x0038, 4, 0x0012, 0xfd28, 0x000f]);
        assert_eq!(loop_body["structured_pseudocode"], json!([
            "while (!(v0 == 0)) {", "    v0 = 0;", "}", "return v0;"
        ]));
        let second_branch = selected(&[0x0038, 4, 0x0039, 2, 0x000f]);
        assert!(second_branch["structured_pseudocode"].is_null());
        assert!(second_branch["pseudocode"].is_array());
    }
    #[test]
    fn preserves_branch_labels_on_nops_after_early_returns() {
        let mut bytes = vec![0u8; 16];
        bytes[0] = 1;
        bytes[12] = 5;
        for word in [0x0039u16, 3, 0x000e, 0, 0x000e] {
            bytes.extend(word.to_le_bytes());
        }
        let code = instructions(&bytes, 0).unwrap();
        assert_eq!(code["pseudocode"], json!(["if (v0 != 0) goto L3;", "return;", "L3:", "nop;", "return;"]));
    }

    #[test]
    fn renders_shared_and_nested_handlers_but_rejects_cycles() {
        let mut bytes = vec![0u8; 16];
        bytes[0] = 2;
        bytes[6] = 2;
        bytes[12] = 10;
        for word in [0x0093u16, 0x0100, 0x000f, 0x010d, 0x0094, 0x0100, 0x000f, 0x010d, 0x0012, 0x000f] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend([0,0,0,0,2,0,1,0, 4,0,0,0,2,0,3,0, 2,0,3,0,7]);
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode"][5], "    try {");
        assert_eq!(result["pseudocode"][6], "        v0 = dex::rem_int(v0, v1);");
        assert_eq!(result["pseudocode"][8], "    catch (* caught_exception) {");
        bytes[12] = 7;
        bytes[30..32].fill(0);
        bytes.drain(32..36);
        bytes[46] = 1;
        bytes[48] = 1;
        bytes.truncate(51);
        let cyclic = instructions(&bytes, 0).unwrap();
        assert_eq!(cyclic["exceptions"]["instruction_boundaries_checked"], true);
        assert!(cyclic["pseudocode"].is_null());

        bytes.truncate(16);
        bytes[12] = 8;
        for word in [0x0093u16, 0x0100, 0x0094, 0x0100, 0x000f, 0x010d, 0x0012, 0x000f] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend([0,0,0,0,2,0,1,0, 2,0,0,0,2,0,1,0, 1,0,5]);
        let result = instructions(&bytes, 0).unwrap();
        let lines = result["pseudocode"].as_array().unwrap();
        assert_eq!(lines.iter().filter(|line| **line == "catch (* caught_exception) {").count(), 2);
        assert_eq!(lines.last().unwrap(), "return v0;");
    }

    #[test]
    fn labels_guarded_branches_and_shared_normal_exit() {
        let mut bytes = vec![0u8; 16];
        bytes[0] = 2;
        bytes[6] = 1;
        bytes[12] = 8;
        for word in [0x0138u16, 7, 0x0093, 0x0100, 0x0328, 0x010d, 0x0012, 0x000f] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend([2,0,0,0,2,0,1,0,1,0,5]);
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode_style"], "labeled");
        assert_eq!(result["pseudocode"], json!([
            "protect [L2, L4) catch * -> L5;", "if (v1 == 0) goto L7;", "L2:",
            "v0 = dex::div_int(v0, v1);", "L4:", "goto L7;", "L5:",
            "v1 = caught_exception;", "v0 = 0;", "L7:", "return v0;"
        ]));
        bytes[18] = 5;
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
        bytes[18] = 7;
        bytes[24..26].fill(0);
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
    }

    #[test]
    fn renders_guarded_division_with_catch_all_and_rejects_fallthrough() {
        let mut bytes = vec![0u8; 16];
        bytes[0] = 2;
        bytes[6] = 1;
        bytes[12] = 6;
        for word in [0x0093u16, 0x0100, 0x000f, 0x010d, 0x0012, 0x000f] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend([0,0,0,0,2,0,1,0,1,0,3]);
        let body = instructions(&bytes, 0).unwrap();
        assert_eq!(body["pseudocode"], json!(["try {", "    v0 = dex::div_int(v0, v1);",
            "}", "catch (* caught_exception) {", "    v1 = caught_exception;", "    v0 = 0;",
            "    return v0;", "}", "return v0;"]));
        bytes[20] = 0;
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
    }

    #[test]
    fn labels_two_register_branches_and_backward_jumps() {
        let mut bytes = vec![0u8; 16];
        bytes[0] = 2;
        bytes[12] = 5;
        for word in [0x1035u16, 4, 0x1012, 0xfd28, 0x000f] {
            bytes.extend(word.to_le_bytes());
        }
        let code = instructions(&bytes, 0).unwrap();
        assert_eq!(code["pseudocode"], json!(["L0:", "if (v0 >= v1) goto L4;", "v0 = 1;", "goto L0;", "L4:", "return v0;"]));
        bytes[6] = 1;
        assert!(instructions(&bytes, 0).unwrap()["pseudocode"].is_null());
    }

    #[test]
    fn reconstructs_unary_and_bitwise_operations() {
        let mut bytes = vec![0u8; 24];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x017bu16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x10b5u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode"][1], "v1 = i32::wrapping_neg(v0);");
        assert_eq!(result["pseudocode"][2], "v0 = v0 & v1;");
    }
    #[test]
    fn handles_extended_move_and_disassembles_array_access() {
        let mut bytes = vec![0u8; 26];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&5u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x0002u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&1u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x0044u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x0100u16.to_le_bytes());
        bytes[24..26].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(
            result["instructions"][0]["instruction"],
            "move/from16 v0, v1"
        );
        assert_eq!(result["instructions"][1]["instruction"], "aget v0, v0, v1");
        assert_eq!(result["pseudocode"][1], "v0 = v0[v1];");
        bytes[20] = 0x4b;
        let stored = instructions(&bytes, 0).unwrap();
        assert_eq!(stored["pseudocode"][1], "v0[v1] = v0;");
        for (op, instruction, expression) in [
            (0x46u8, "aget-object v0, v0, v1", "v0 = v0[v1];"),
            (0x4d, "aput-object v0, v0, v1", "v0[v1] = v0;"),
        ] {
            bytes[20] = op;
            let code = instructions(&bytes, 0).unwrap();
            assert_eq!(code["instructions"][1]["instruction"], instruction);
            assert_eq!(code["pseudocode"][1], expression);
            for offset in [21, 22, 23] {
                let mut invalid = bytes.clone();
                invalid[offset] = 2;
                assert!(instructions(&invalid, 0).is_err());
            }
        }
        for (offset, value) in [(21, 2u8), (22, 2), (23, 2)] {
            let mut invalid = bytes.clone();
            invalid[offset] = value;
            assert!(instructions(&invalid, 0).is_err());
        }
    }
    #[test]
    fn disassembles_invokes_and_rejects_bad_registers() {
        let mut bytes = vec![0u8; 24];
        bytes[..2].copy_from_slice(&2u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x206eu16.to_le_bytes());
        bytes[18..20].copy_from_slice(&3u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0x0010u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x000eu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(
            result["instructions"][0]["instruction"],
            "invoke-virtual {v0, v1}, method@3"
        );
        assert!(result["pseudocode"].is_null());
        bytes[20] = 0x30;
        assert!(instructions(&bytes, 0).is_err());
    }
    #[test]
    fn reconstructs_signed_literal_arithmetic() {
        let mut bytes = vec![0u8; 24];
        bytes[..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
        bytes[16..18].copy_from_slice(&0x5012u16.to_le_bytes());
        bytes[18..20].copy_from_slice(&0x00d8u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&0xff00u16.to_le_bytes());
        bytes[22..24].copy_from_slice(&0x000fu16.to_le_bytes());
        let result = instructions(&bytes, 0).unwrap();
        assert_eq!(result["pseudocode"][1], "v0 = i32::wrapping_add(v0, -1);");
    }
}

#[cfg(test)]
mod wide_field_tests {
    use super::*;

    fn fixture(op: u8, ty: u8) -> Vec<u8> {
        let mut bytes = vec![0u8; 256];
        for (at, value) in [(56,3u32),(60,112),(64,2),(68,124),(80,1),(84,132),
            (112,160),(116,180),(120,184),(124,0),(128,1)] {
            bytes[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[134..136].copy_from_slice(&1u16.to_le_bytes());
        bytes[136..140].copy_from_slice(&2u32.to_le_bytes());
        bytes[160..168].copy_from_slice(b"\x06LTest;\0");
        bytes[180..183].copy_from_slice(&[1,ty,0]);
        bytes[184..191].copy_from_slice(b"\x05value\0");
        bytes[208..210].copy_from_slice(&3u16.to_le_bytes());
        bytes[220..224].copy_from_slice(&3u32.to_le_bytes());
        bytes[224] = op;
        bytes[225] = if op <= 0x5f {0x20} else {0};
        bytes[228] = 0x0e;
        bytes
    }

    #[test]
    fn reconstructs_instance_and_static_wide_fields_and_checks_types() {
        for ty in [b'J',b'D'] {
            for op in [0x53,0x5a,0x61,0x68] {
                let bytes = fixture(op,ty);
                let report = instructions(&bytes,208).unwrap();
                let line = report["pseudocode"][0].as_str().unwrap();
                assert!(line.contains("wide(v0, v1)"),"{report}");
                assert!(line.contains("value"),"{report}");
                assert_eq!(line.starts_with("wide"),matches!(op,0x53|0x61));
                let target = super::super::dex_refs::resolve(&bytes,&bytes,"field",0).unwrap();
                let selected = json!({"dex":"classes.dex","dex_method_index":0,"code":{
                    "methods":[{"method_index":0,"name":"save","code":report}],
                    "references":[{"kind":"field","caller_method_index":0,"target_index":0,
                        "offset_code_units":0,"instruction":report["instructions"][0]["instruction"],"target":target}]
                }});
                let card = super::super::method_view::preview("inspect_binary",&selected.to_string()).unwrap();
                assert!(!card.partial);
                assert!(card.references.unwrap().contains("LTest;.value"));
                let incompatible = fixture(op,b'I');
                assert!(instructions(&incompatible,208).unwrap()["pseudocode"].is_null());
            }
        }
    }

    #[test]
    fn rejects_wide_fields_without_second_register() {
        for op in [0x53,0x5a,0x61,0x68] {
            let mut bytes = fixture(op,b'J');
            bytes[225] = if op <= 0x5f {0x22} else {2};
            assert!(instructions(&bytes,208).unwrap_err().contains("pair out of bounds"));
        }
    }
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    fn body(words: &[u16]) -> Vec<u8> {
        let mut bytes = vec![0u8;16];
        bytes[0..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[12..16].copy_from_slice(&(words.len() as u32).to_le_bytes());
        for word in words {bytes.extend_from_slice(&word.to_le_bytes());}
        bytes
    }

    #[test]
    fn packed_switch_preserves_negative_keys_defaults_and_labels() {
        let bytes = body(&[0x002b,6,0,0x1012,0x000f,0x000f,0x0100,1,0xffff,0xffff,5,0]);
        let report = instructions(&bytes,0).unwrap();
        assert_eq!(report["complete"],true,"{report}");
        assert_eq!(report["decoded_code_units"],12);
        assert_eq!(report["instructions"].as_array().unwrap().len(),4);
        assert_eq!(report["data_payloads"][0]["offset_code_units"],6);
        assert_eq!(report["instructions"][0]["switch"]["cases"][0],json!({"key":-1,"target_code_units":5}));
        assert!(report["pseudocode"].as_array().unwrap().iter().any(|line| line == "L3:"));
        assert!(report["pseudocode"][0].as_str().unwrap().contains("case -1: goto L5; default: goto L3;"));
    }

    #[test]
    fn sparse_switch_preserves_extreme_sorted_keys_and_backward_targets() {
        let bytes = body(&[0x002c,6,0,0x1012,0x000f,0x000f,0x0200,2,0,0x8000,0xffff,0x7fff,5,0,0,0]);
        let report = instructions(&bytes,0).unwrap();
        assert_eq!(report["complete"],true,"{report}");
        assert_eq!(report["instructions"][0]["switch"]["cases"][0]["key"],i32::MIN);
        assert_eq!(report["instructions"][0]["switch"]["cases"][1]["key"],i32::MAX);
        assert!(report["pseudocode"][0].as_str().unwrap().starts_with("L0:"));
    }

    #[test]
    fn fills_array_from_aligned_payload_without_decoding_data_as_instructions() {
        let words = [0x0026, 4, 0, 0x000e, 0x0300, 1, 3, 0, 0x0201, 3];
        let report = instructions(&body(&words), 0).unwrap();
        assert_eq!(report["complete"], true);
        assert_eq!(report["data_payloads"][0]["element_count"], 3);
        assert_eq!(report["data_payloads"][0]["sample_raw_bits"], json!(["0x01","0x02","0x03"]));
        assert_eq!(report["data_payloads"][0]["sample_truncated"], false);
        let mut words = vec![0x0026, 4, 0, 0x000e, 0x0300, 2, 17, 0];
        words.extend(0xff00..0xff11);
        let report = instructions(&body(&words), 0).unwrap();
        let payload = &report["data_payloads"][0];
        assert_eq!(payload["sample_raw_bits"].as_array().unwrap().len(), 16);
        assert_eq!(payload["sample_raw_bits"][0], "0xff00");
        assert_eq!(payload["sample_truncated"], true);
        assert_eq!(report["pseudocode"][0], "dex::fill_array_data(v0, payload@4);");
        assert!(instructions(&body(&words[..9]), 0).is_err());
    }

    #[test]
    fn payload_alignment_padding_does_not_break_pseudocode() {
        let words = [0x0012, 0x0026, 5, 0, 0x000e, 0, 0x0300, 1, 1, 0, 0x0042];
        let report = instructions(&body(&words), 0).unwrap();
        assert_eq!(report["complete"], true);
        assert_eq!(report["instructions"].as_array().unwrap().len(), 3);
        assert_eq!(report["data_payloads"][0]["offset_code_units"], 6);
        let mut invalid = words;
        invalid[4] = 0x0128;
        assert!(instructions(&body(&invalid), 0).is_err());
    }

    #[test]
    fn large_switch_keeps_disassembly_and_reports_omitted_cases() {
        let mut words = vec![0x002b,6,0,0x1012,0x000f,0x000f,0x0100,129,0,0];
        for _ in 0..129 {words.extend([5,0]);}
        let report = instructions(&body(&words),0).unwrap();
        assert_eq!(report["decoded_all"],true);
        assert_eq!(report["complete"],false);
        let details = &report["instructions"][0]["switch"];
        assert_eq!(details["cases_truncated"],true);
        assert_eq!(details["case_count"],129);
        assert_eq!(details["cases"].as_array().unwrap().len(),128);
    }

    #[test]
    fn switch_rejects_malformed_tables_and_noninstruction_case_targets() {
        let valid = [0x002b,6,0,0x1012,0x000f,0x000f,0x0100,1,0,0,5,0];
        for (index,value) in [(1,7),(1,0xffff),(6,0x0200),(7,129),(10,1),(10,6),(10,12)] {
            let mut words = valid;
            words[index] = value;
            assert!(instructions(&body(&words),0).is_err(),"index={index} value={value}");
        }
        let unsorted = body(&[0x002c,6,0,0x1012,0x000f,0x000f,0x0200,2,1,0,0,0,5,0,5,0]);
        assert!(instructions(&unsorted,0).unwrap_err().contains("strictly increasing"));
        let short = body(&valid[..11]);
        assert!(instructions(&short,0).unwrap_err().contains("Truncated"));
    }
}

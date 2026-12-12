use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2)
            .ok_or("Truncated resource table")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        b.get(at..at + 4)
            .ok_or("Truncated resource table")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn chunk(b: &[u8], at: usize) -> Result<(u16, usize, usize), String> {
    let kind = u16_at(b, at)?;
    let header = u16_at(b, at + 2)? as usize;
    let size = u32_at(b, at + 4)? as usize;
    if header < 8 || size < header || at.checked_add(size).is_none_or(|n| n > b.len()) {
        return Err("Invalid resource chunk bounds".into());
    }
    Ok((kind, header, size))
}

pub fn resolve(table: &[u8], manifest: &mut Value) -> Result<(), String> {
    let (_, root_header, root_size) = chunk(table, 0)?;
    if u16_at(table, 0)? != 2 || root_header < 12 || root_size != table.len() {
        return Err("Expected Android resource table".into());
    }
    let mut wanted = HashSet::new();
    if let Some(elements) = manifest["elements"].as_array() {
        for element in elements {
            if let Some(refs) = element["resource_references"].as_array() {
                for reference in refs {
                    if let Some(id) = reference["id"]
                        .as_str()
                        .and_then(|s| s.strip_prefix("0x"))
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                    {
                        wanted.insert(id);
                    }
                }
            }
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    if wanted.len() > 512 {
        return Err("Manifest resource reference limit exceeded".into());
    }
    let mut strings = Vec::new();
    let mut values: HashMap<u32, Value> = HashMap::new();
    let mut chunk_count = 0usize;
    let mut pos = root_header;
    while pos < root_size {
        let (kind, head, size) = chunk(table, pos)?;
        chunk_count += 1;
        if chunk_count > 4096 {
            return Err("Resource chunk limit exceeded".into());
        }
        let part = &table[pos..pos + size];
        if kind == 1 {
            strings = super::manifest::pool(part)?;
        }
        if kind == 0x200 {
            if head < 284 {
                return Err("Invalid resource package header".into());
            }
            let package_id = u32_at(part, 8)?;
            if package_id > 255 {
                return Err("Invalid resource package ID".into());
            }
            let type_offset = if head >= 288 { u32_at(part, 284)? } else { 0 };
            let mut inner = head;
            while inner < part.len() {
                let (child_kind, child_head, child_size) = chunk(part, inner)?;
                chunk_count += 1;
                if chunk_count > 4096 {
                    return Err("Resource chunk limit exceeded".into());
                }
                let ty = &part[inner..inner + child_size];
                if child_kind == 0x201 {
                    if child_head < 24 {
                        return Err("Invalid resource type header".into());
                    }
                    let type_id = u32::from(ty[8])
                        .checked_add(type_offset)
                        .ok_or("Resource type overflow")?;
                    let flags = ty[9];
                    let count = u32_at(ty, 12)? as usize;
                    let start = u32_at(ty, 16)? as usize;
                    let config_size = u32_at(ty, 20)? as usize;
                    if config_size < 4
                        || 20usize
                            .checked_add(config_size)
                            .is_none_or(|x| x > child_head)
                    {
                        return Err("Invalid resource configuration".into());
                    }
                    let default_config = ty[24..20 + config_size].iter().all(|&x| x == 0);
                    if flags == 0 && default_config && type_id <= 255 {
                        if count > 65536
                            || child_head
                                .checked_add(count * 4)
                                .is_none_or(|x| x > ty.len())
                            || start > ty.len()
                            || start < child_head + count * 4
                        {
                            return Err("Invalid resource entry offsets".into());
                        }
                        for &id in &wanted {
                            if id >> 24 != package_id || (id >> 16) & 255 != type_id {
                                continue;
                            }
                            let index = (id & 0xffff) as usize;
                            if index >= count {
                                continue;
                            }
                            let offset = u32_at(ty, child_head + index * 4)?;
                            if offset == u32::MAX {
                                continue;
                            }
                            let entry = start
                                .checked_add(offset as usize)
                                .ok_or("Resource offset overflow")?;
                            let entry_size = u16_at(ty, entry)? as usize;
                            let entry_flags = u16_at(ty, entry + 2)?;
                            if entry_size < 8 || entry_flags & 1 != 0 {
                                continue;
                            }
                            let value_at = entry
                                .checked_add(entry_size)
                                .ok_or("Resource offset overflow")?;
                            if u16_at(ty, value_at)? != 8 {
                                return Err("Invalid resource value".into());
                            }
                            let value_type =
                                *ty.get(value_at + 3).ok_or("Truncated resource value")?;
                            let data = u32_at(ty, value_at + 4)?;
                            let value = match value_type {
                                3 => strings.get(data as usize).map(|s| json!(s)),
                                0x10 => Some(json!(data as i32)),
                                0x11 => Some(json!(format!("0x{data:08x}"))),
                                0x12 => Some(json!(data != 0)),
                                _ => None,
                            };
                            if let Some(value) = value {
                                values.insert(id, value);
                            }
                        }
                    }
                }
                inner += child_size;
            }
        }
        pos += size;
    }
    if let Some(elements) = manifest["elements"].as_array_mut() {
        for element in elements {
            if let Some(refs) = element["resource_references"].as_array_mut() {
                for reference in refs {
                    if let Some(id) = reference["id"]
                        .as_str()
                        .and_then(|s| s.strip_prefix("0x"))
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                    {
                        if let Some(value) = values.get(&id) {
                            reference["resolved_default"] = value.clone();
                        } else {
                            reference["unresolved"] =
                                json!("No supported default scalar value in this APK");
                        }
                    }
                }
            }
        }
    }
    manifest["resource_resolution"] = json!({"resolved_count":values.len(),"scope":"Default scalar values in this APK only; configuration variants, aliases, complex entries, sparse tables and framework resources are not resolved."});
    Ok(())
}

#[cfg(test)]
pub(crate) fn sample_table() -> Vec<u8> {
    let mut pool = vec![0u8; 32];
    pool[0..2].copy_from_slice(&1u16.to_le_bytes());
    pool[2..4].copy_from_slice(&28u16.to_le_bytes());
    pool[8..12].copy_from_slice(&1u32.to_le_bytes());
    pool[16..20].copy_from_slice(&0x100u32.to_le_bytes());
    pool[20..24].copy_from_slice(&32u32.to_le_bytes());
    pool.extend_from_slice(b"\x04\x04Demo\0\0");
    let pool_size = pool.len() as u32;
    pool[4..8].copy_from_slice(&pool_size.to_le_bytes());
    let mut ty = vec![0u8; 44];
    ty[0..2].copy_from_slice(&0x201u16.to_le_bytes());
    ty[2..4].copy_from_slice(&24u16.to_le_bytes());
    ty[4..8].copy_from_slice(&44u32.to_le_bytes());
    ty[8] = 1;
    ty[12..16].copy_from_slice(&1u32.to_le_bytes());
    ty[16..20].copy_from_slice(&28u32.to_le_bytes());
    ty[20..24].copy_from_slice(&4u32.to_le_bytes());
    ty[28..30].copy_from_slice(&8u16.to_le_bytes());
    ty[36..38].copy_from_slice(&8u16.to_le_bytes());
    ty[39] = 3;
    let mut package = vec![0u8; 288];
    package[0..2].copy_from_slice(&0x200u16.to_le_bytes());
    package[2..4].copy_from_slice(&288u16.to_le_bytes());
    package[4..8].copy_from_slice(&332u32.to_le_bytes());
    package[8..12].copy_from_slice(&0x7fu32.to_le_bytes());
    package.extend(ty);
    let mut table = vec![0u8; 12];
    table[0..2].copy_from_slice(&2u16.to_le_bytes());
    table[2..4].copy_from_slice(&12u16.to_le_bytes());
    table[4..8].copy_from_slice(&((12 + pool.len() + package.len()) as u32).to_le_bytes());
    table[8..12].copy_from_slice(&1u32.to_le_bytes());
    table.extend(pool);
    table.extend(package);
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_only_known_default_values_and_rejects_truncation() {
        let table = sample_table();
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000","attribute":"label"},{"id":"0x01010001","attribute":"theme"}]}]});
        resolve(&table, &mut manifest).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        assert!(manifest["elements"][0]["resource_references"][1]["unresolved"].is_string());
        assert!(resolve(&table[..table.len() - 1], &mut manifest).is_err());
    }
}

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

fn resource_value(
    bytes: &[u8],
    at: usize,
    strings: &[String],
    wanted: &mut HashSet<u32>,
) -> Result<Value, String> {
    if u16_at(bytes, at)? != 8 {
        return Err("Invalid resource value".into());
    }
    let kind = *bytes.get(at + 3).ok_or("Truncated resource value")?;
    let data = u32_at(bytes, at + 4)?;
    Ok(match kind {
        1 => {
            if wanted.len() < 512 {
                wanted.insert(data);
            }
            json!({"reference":format!("0x{data:08x}")})
        }
        3 => json!(
            strings
                .get(data as usize)
                .ok_or("Resource string index out of bounds")?
        ),
        0x10 => json!(data as i32),
        0x11 => json!(format!("0x{data:08x}")),
        0x12 => json!(data != 0),
        _ => json!({"type":kind,"data":data,"unsupported":true}),
    })
}

fn follow_alias(id: u32, values: &HashMap<u32, Value>) -> Result<Value, &'static str> {
    let mut current = id;
    let mut seen = HashSet::new();
    for _ in 0..16 {
        if !seen.insert(current) {
            return Err("Alias cycle");
        }
        let value = values
            .get(&current)
            .ok_or("Default value or alias target unavailable")?;
        if value.get("unsupported") == Some(&json!(true)) {
            return Err("Unsupported resource value type");
        }
        if let Some(reference) = value.get("reference").and_then(Value::as_str) {
            current = u32::from_str_radix(reference.strip_prefix("0x").ok_or("Invalid alias")?, 16)
                .map_err(|_| "Invalid alias")?;
        } else {
            return Ok(value.clone());
        }
    }
    Err("Alias depth limit exceeded")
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
    let mut values: HashMap<u32, Value> = HashMap::new();
    let mut variants: HashMap<u32, Vec<Value>> = HashMap::new();
    let mut truncated_variants = HashSet::new();
    let mut processed_items = 0usize;
    for _ in 0..16 {
        let previous_wanted = wanted.len();
        let mut strings = Vec::new();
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
                            || config_size > 256
                            || 20usize
                                .checked_add(config_size)
                                .is_none_or(|x| x > child_head)
                        {
                            return Err("Invalid resource configuration".into());
                        }
                        let default_config = ty[24..20 + config_size].iter().all(|&x| x == 0);
                        if flags == 0 && type_id <= 255 {
                            if count > 65536
                                || child_head
                                    .checked_add(count * 4)
                                    .is_none_or(|x| x > ty.len())
                                || start > ty.len()
                                || start < child_head + count * 4
                            {
                                return Err("Invalid resource entry offsets".into());
                            }
                            let requested: Vec<u32> = wanted.iter().copied().collect();
                            for id in requested {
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
                                if entry_size < 8 {
                                    return Err("Invalid resource entry".into());
                                }
                                let value_at = entry
                                    .checked_add(entry_size)
                                    .ok_or("Resource offset overflow")?;
                                processed_items += 1;
                                if processed_items > 8192 {
                                    return Err("Resource inspection budget exceeded".into());
                                }
                                let value = if entry_flags & 1 != 0 {
                                    if entry_size < 16 {
                                        return Err("Invalid complex resource entry".into());
                                    }
                                    let parent = u32_at(ty, entry + 8)?;
                                    let count = u32_at(ty, entry + 12)? as usize;
                                    processed_items += count;
                                    if processed_items > 8192 {
                                        return Err("Resource inspection budget exceeded".into());
                                    }
                                    if count > 64
                                        || value_at
                                            .checked_add(count * 12)
                                            .is_none_or(|n| n > ty.len())
                                    {
                                        return Err("Complex resource exceeds limits".into());
                                    }
                                    let mut items = Vec::new();
                                    for n in 0..count {
                                        let at = value_at + n * 12;
                                        items.push(json!({"name_id":format!("0x{:08x}",u32_at(ty,at)?),"value":resource_value(ty, at + 4, &strings, &mut wanted)?}));
                                    }
                                    json!({"kind":"complex","parent":format!("0x{parent:08x}"),"items":items})
                                } else {
                                    resource_value(ty, value_at, &strings, &mut wanted)?
                                };
                                if default_config {
                                    values.insert(id, value.clone());
                                }
                                let list = variants.entry(id).or_default();
                                let config = ty[24..20 + config_size]
                                    .iter()
                                    .map(|b| format!("{b:02x}"))
                                    .collect::<String>();
                                let item = json!({"default":default_config,"configuration_hex":config,"value":value});
                                if !list.contains(&item) {
                                    if list.len() < 32 {
                                        list.push(item);
                                    } else {
                                        truncated_variants.insert(id);
                                    }
                                }
                            }
                        }
                    }
                    inner += child_size;
                }
            }
            pos += size;
        }
        if wanted.len() == previous_wanted {
            break;
        }
    }
    let mut resolved_count = 0usize;
    if let Some(elements) = manifest["elements"].as_array_mut() {
        for element in elements {
            if let Some(refs) = element["resource_references"].as_array_mut() {
                for reference in refs {
                    if let Some(id) = reference["id"]
                        .as_str()
                        .and_then(|s| s.strip_prefix("0x"))
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                    {
                        if let Some(items) = variants.get(&id) {
                            reference["variants"] = json!(items);
                        }
                        if truncated_variants.contains(&id) {
                            reference["variants_truncated"] = json!(true);
                        }
                        if let Ok(value) = follow_alias(id, &values) {
                            reference["resolved_default"] = value;
                            resolved_count += 1;
                        } else {
                            reference["unresolved"] = json!(follow_alias(id, &values).unwrap_err());
                        }
                    }
                }
            }
        }
    }
    manifest["resource_resolution"] = json!({"resolved_count":resolved_count,"scope":"Variants are reported with raw configuration bytes; default aliases are followed up to 16 links. Complex entries list parent and raw items. Sparse tables, inherited styles, framework and split resources are not resolved."});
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
    fn scalar(kind: u8, data: u32) -> Vec<u8> {
        let mut entry = vec![0u8; 16];
        entry[..2].copy_from_slice(&8u16.to_le_bytes());
        entry[8..10].copy_from_slice(&8u16.to_le_bytes());
        entry[11] = kind;
        entry[12..16].copy_from_slice(&data.to_le_bytes());
        entry
    }
    fn type_chunk(config: &[u8], entries: &[Vec<u8>]) -> Vec<u8> {
        let header = 24 + config.len();
        let start = header + 4 * entries.len();
        let mut result = vec![0; start];
        result[..2].copy_from_slice(&0x201u16.to_le_bytes());
        result[2..4].copy_from_slice(&(header as u16).to_le_bytes());
        result[8] = 1;
        result[12..16].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        result[16..20].copy_from_slice(&(start as u32).to_le_bytes());
        result[20..24].copy_from_slice(&((4 + config.len()) as u32).to_le_bytes());
        result[24..header].copy_from_slice(config);
        for (index, entry) in entries.iter().enumerate() {
            let offset = (result.len() - start) as u32;
            result[header + index * 4..header + index * 4 + 4]
                .copy_from_slice(&offset.to_le_bytes());
            result.extend(entry);
        }
        let size = result.len() as u32;
        result[4..8].copy_from_slice(&size.to_le_bytes());
        result
    }
    fn table_with_types(types: &[Vec<u8>]) -> Vec<u8> {
        let sample = sample_table();
        let package = 12 + 40;
        let mut table = sample[..package + 288].to_vec();
        for ty in types {
            table.extend(ty);
        }
        let total = table.len() as u32;
        table[4..8].copy_from_slice(&total.to_le_bytes());
        table[package + 4..package + 8].copy_from_slice(&(total - package as u32).to_le_bytes());
        table
    }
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
    #[test]
    fn reports_variants_resolves_aliases_and_detects_cycles() {
        let default = type_chunk(&[], &[scalar(1, 0x7f010001), scalar(3, 0)]);
        let variant = type_chunk(b"en\0\0", &[scalar(0x10, 42), scalar(3, 0)]);
        let table = table_with_types(&[default, variant]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(&table, &mut manifest).unwrap();
        let result = &manifest["elements"][0]["resource_references"][0];
        assert_eq!(result["resolved_default"], "Demo");
        assert_eq!(result["variants"].as_array().unwrap().len(), 2);
        assert_eq!(result["variants"][1]["value"], 42);
        let cyclic = type_chunk(&[], &[scalar(1, 0x7f010001), scalar(1, 0x7f010000)]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(&table_with_types(&[cyclic]), &mut manifest).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["unresolved"],
            "Alias cycle"
        );
    }
    #[test]
    fn reports_complex_bag_and_rejects_truncated_items() {
        let mut bag = vec![0u8; 28];
        bag[..2].copy_from_slice(&16u16.to_le_bytes());
        bag[2..4].copy_from_slice(&1u16.to_le_bytes());
        bag[12..16].copy_from_slice(&1u32.to_le_bytes());
        bag[16..20].copy_from_slice(&0x01010000u32.to_le_bytes());
        bag[20..22].copy_from_slice(&8u16.to_le_bytes());
        bag[23] = 0x10;
        bag[24..28].copy_from_slice(&7u32.to_le_bytes());
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(
            &table_with_types(&[type_chunk(&[], &[bag.clone()])]),
            &mut manifest,
        )
        .unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["resolved_default"]["items"][0]["value"],
            7
        );
        bag[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert!(resolve(&table_with_types(&[type_chunk(&[], &[bag])]), &mut manifest).is_err());
    }
}

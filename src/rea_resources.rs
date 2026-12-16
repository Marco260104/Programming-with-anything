use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageRemap {
    pub table: usize,
    pub from: u8,
    pub to: u8,
}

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

struct EntryIndex<'a> {
    bytes: &'a [u8],
    flags: u8,
}

impl<'a> EntryIndex<'a> {
    fn new(ty: &'a [u8], header: usize, start: usize, count: usize, flags: u8) -> Result<Self, String> {
        let width = match flags {
            0 | 1 => 4,
            2 => 2,
            _ => return Err("Unsupported resource index flags".into()),
        };
        if count > 65536 || start > ty.len() || start < header || count * width > start - header {
            return Err("Invalid resource entry offsets".into());
        }
        let bytes = &ty[header..header + count * width];
        if flags == 1 {
            let mut previous = None;
            for pair in bytes.chunks_exact(4) {
                let id = u16_at(pair, 0)?;
                if previous.is_some_and(|prev| id <= prev) {
                    return Err("Unsorted or duplicate sparse resource index".into());
                }
                previous = Some(id);
            }
        }
        Ok(Self { bytes, flags })
    }

    fn offset(&self, id: u16) -> Result<Option<usize>, String> {
        let index = usize::from(id);
        match self.flags {
            1 => {
                let mut low = 0;
                let mut high = self.bytes.len() / 4;
                while low < high {
                    let mid = low + (high - low) / 2;
                    match u16_at(self.bytes, mid * 4)?.cmp(&id) {
                        std::cmp::Ordering::Less => low = mid + 1,
                        std::cmp::Ordering::Greater => high = mid,
                        std::cmp::Ordering::Equal => {
                            return Ok(Some(usize::from(u16_at(self.bytes, mid * 4 + 2)?) * 4));
                        }
                    }
                }
                Ok(None)
            }
            2 if index < self.bytes.len() / 2 => {
                let offset = u16_at(self.bytes, index * 2)?;
                Ok((offset != u16::MAX).then_some(usize::from(offset) * 4))
            }
            0 if index < self.bytes.len() / 4 => {
                let offset = u32_at(self.bytes, index * 4)?;
                Ok((offset != u32::MAX).then_some(offset as usize))
            }
            _ => Ok(None),
        }
    }
}

fn resource_value(
    bytes: &[u8],
    at: usize,
    strings: &[String],
    wanted: &mut HashSet<u32>,
    table: usize,
    remaps: &[PackageRemap],
) -> Result<Value, String> {
    let end = at.checked_add(8).ok_or("Resource value offset overflow")?;
    let value = bytes.get(at..end).ok_or("Truncated resource value")?;
    if u16_at(value, 0)? != 8 || value[2] != 0 {
        return Err("Invalid resource value header".into());
    }
    let kind = value[3];
    let data = u32_at(value, 4)?;
    decode_value(kind, data, strings, wanted, table, remaps)
}

fn decode_value(
    kind: u8,
    data: u32,
    strings: &[String],
    wanted: &mut HashSet<u32>,
    table: usize,
    remaps: &[PackageRemap],
) -> Result<Value, String> {
    Ok(match kind {
        0 if data <= 1 => json!({"null_kind":if data == 0 {"undefined"} else {"empty"}}),
        1 => {
            if wanted.len() < 512 {
                wanted.insert(data);
            }
            json!({"reference":format!("0x{data:08x}")})
        }
        2 => json!({"theme_attribute":format!("0x{data:08x}"),"requires_theme":true}),
        8 => {
            let source = (data >> 24) as u8;
            if let Some(map) = remaps.iter().find(|m| m.table == table && m.from == source) {
                let mapped = (data & 0x00ff_ffff) | (u32::from(map.to) << 24);
                json!({"theme_attribute":format!("0x{mapped:08x}"),"dynamic_original":format!("0x{data:08x}"),"requires_theme":true})
            } else {
                json!({"dynamic_attribute":format!("0x{data:08x}"),"requires_theme":true,"package_mapping_unavailable":true})
            }
        }
        7 => {
            let source = (data >> 24) as u8;
            if let Some(map) = remaps.iter().find(|m| m.table == table && m.from == source) {
                let mapped = (data & 0x00ff_ffff) | (u32::from(map.to) << 24);
                if wanted.len() < 512 {
                    wanted.insert(mapped);
                }
                json!({"reference":format!("0x{mapped:08x}"),"dynamic_original":format!("0x{data:08x}")})
            } else {
                json!({"dynamic_reference":format!("0x{data:08x}"),"unsupported":true})
            }
        }
        3 => json!(
            strings
                .get(data as usize)
                .ok_or("Resource string index out of bounds")?
        ),
        4 => {
            let value = f32::from_bits(data);
            if value.is_finite() { json!({"float":value,"bits":format!("0x{data:08x}")}) }
            else { json!({"float":if value.is_nan() {"NaN"} else if value.is_sign_positive() {"Infinity"} else {"-Infinity"},
                "bits":format!("0x{data:08x}")}) }
        }
        5 | 6 => {
            let units: &[&str] = if kind == 5 { &["px","dp","sp","pt","in","mm"] } else { &["fraction","parent_fraction"] };
            let unit = (data & 15) as usize;
            if let Some(unit) = units.get(unit) {
                let radix = ((data >> 4) & 3) as usize;
                let mantissa = (data as i32) >> 8;
                let value = mantissa as f64 / [1.0,128.0,32768.0,8388608.0][radix];
                json!({"value":value,"unit":unit,"bits":format!("0x{data:08x}")})
            } else {
                json!({"type":kind,"data":data,"unsupported":true})
            }
        }
        0x1c..=0x1f => {
            let encoding = match kind { 0x1c => "ARGB8", 0x1d => "RGB8", 0x1e => "ARGB4", _ => "RGB4" };
            json!({"color_argb":format!("#{data:08x}"),"encoding":encoding,"bits":format!("0x{data:08x}")})
        }
        0x10 => json!(data as i32),
        0x11 => json!(format!("0x{data:08x}")),
        0x12 => json!(data != 0),
        _ => json!({"type":kind,"data":data,"unsupported":true}),
    })
}

fn resource_id(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

fn resolve_value(
    id: u32,
    values: &HashMap<u32, Value>,
    visited: &mut HashSet<u32>,
) -> Result<Value, &'static str> {
    resolve_bounded(id,values,visited,&mut 256)
}

fn resolve_bounded(
    id: u32,
    values: &HashMap<u32, Value>,
    visited: &mut HashSet<u32>,
    remaining: &mut usize,
) -> Result<Value, &'static str> {
    *remaining = remaining.checked_sub(1).ok_or("Resource expansion limit exceeded")?;

    if visited.len() >= 16 {
        return Err("Resource depth limit exceeded");
    }
    if !visited.insert(id) {
        return Err("Alias or style inheritance cycle");
    }
    let value = values
        .get(&id)
        .ok_or("Default value or alias target unavailable")?;
    if value.get("unsupported") == Some(&json!(true)) {
        return Err("Unsupported resource value type");
    }
    let result = if let Some(reference) = value.get("reference").and_then(Value::as_str) {
        resolve_bounded(
            resource_id(reference).ok_or("Invalid alias")?,
            values,
            visited,
            remaining,
        )?
    } else if value["kind"] == "complex" {
        let mut merged = std::collections::BTreeMap::new();
        let parent = value["parent"]
            .as_str()
            .and_then(resource_id)
            .ok_or("Invalid style parent")?;
        if parent != 0 {
            let inherited = resolve_bounded(parent, values, visited, remaining)?;
            let items = inherited["merged_items"]
                .as_array()
                .ok_or("Style parent is not a complex resource")?;
            for item in items {
                let name = item["name_id"].as_str().ok_or("Invalid style item")?;
                merged.insert(name.to_owned(), item.clone());
            }
        }
        for item in value["items"]
            .as_array()
            .ok_or("Invalid complex resource")?
        {
            let name = item["name_id"].as_str().ok_or("Invalid style item")?;
            merged.insert(name.to_owned(), item.clone());
        }
        let mut items: Vec<Value> = merged.into_values().collect();
        for item in &mut items {
            let Some(target) = item["value"]["reference"].as_str().and_then(resource_id) else {continue};
            if let Some(fields) = item.as_object_mut() {
                fields.remove("resolved_value");
                fields.remove("resolution_error");
            }
            match resolve_bounded(target,values,&mut visited.clone(),remaining) {
                Ok(value) => item["resolved_value"] = value,
                Err(error) => item["resolution_error"] = json!(error),
            }
        }
        let mut expanded = value.clone();
        let unresolved_items = items.iter().filter(|item| {
            item.get("resolution_error").is_some()
                || item["resolved_value"]["resolution_partial"] == true
        }).count();
        expanded["resolution_partial"] = json!(unresolved_items != 0);
        expanded["unresolved_item_count"] = json!(unresolved_items);
        expanded["merged_items"] = json!(items);
        expanded
    } else {
        value.clone()
    };
    visited.remove(&id);
    Ok(result)
}

#[cfg(test)]
pub fn resolve(table: &[u8], manifest: &mut Value) -> Result<(), String> {
    resolve_with_config(table, manifest, None)
}

#[cfg(test)]
pub fn resolve_with_config(
    table: &[u8],
    manifest: &mut Value,
    resource_config_hex: Option<&str>,
) -> Result<(), String> {
    resolve_tables(&[table], manifest, resource_config_hex)
}

#[cfg(test)]
pub fn resolve_tables(
    tables: &[&[u8]],
    manifest: &mut Value,
    resource_config_hex: Option<&str>,
) -> Result<(), String> {
    resolve_tables_mapped(tables, manifest, resource_config_hex, &[])
}

pub fn resolve_tables_mapped(
    tables: &[&[u8]],
    manifest: &mut Value,
    resource_config_hex: Option<&str>,
    remaps: &[PackageRemap],
) -> Result<(), String> {
    if tables.len() > 5 {
        return Err("Too many resource tables".into());
    }
    if remaps.len() > 64
        || remaps
            .iter()
            .any(|m| m.table >= tables.len() || m.from == 0 || m.to == 0)
    {
        return Err("Invalid dynamic package remapping".into());
    }
    let mut unique = HashSet::new();
    if remaps.iter().any(|m| !unique.insert((m.table, m.from))) {
        return Err("Duplicate dynamic package remapping".into());
    }
    for table in tables {
        let (_, root_header, root_size) = chunk(table, 0)?;
        if u16_at(table, 0)? != 2 || root_header < 12 || root_size != table.len() {
            return Err("Expected Android resource table".into());
        }
    }
    let (combined_remaps, auto_remap_issues) = super::dynamic::discover(tables, remaps)?;
    let remaps = combined_remaps.as_slice();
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
        for (table_index, table) in tables.iter().enumerate() {
            let (_, root_header, root_size) = chunk(table, 0)?;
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
                            if type_id <= 255 {
                                let offsets = EntryIndex::new(ty, child_head, start, count, flags)?;
                                let requested: Vec<u32> = wanted.iter().copied().collect();
                                for id in requested {
                                    if id >> 24 != package_id || (id >> 16) & 255 != type_id {
                                        continue;
                                    }
                                    let Some(offset) = offsets.offset(id as u16)? else { continue };
                                    let entry = start.checked_add(offset).ok_or("Resource offset overflow")?;
                                    if entry.checked_add(8).is_none_or(|end| end > ty.len()) {
                                        return Err("Truncated resource entry".into());
                                    }
                                    let entry_flags = u16_at(ty, entry + 2)?;
                                    let compact = entry_flags & 8 != 0;
                                    if compact && entry_flags & 1 != 0 {
                                        return Err("Compact entries cannot contain complex resources".into());
                                    }
                                    let entry_size = if compact { 8 } else { usize::from(u16_at(ty, entry)?) };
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
                                    let value = if compact {
                                        decode_value((entry_flags >> 8) as u8, u32_at(ty, entry + 4)?,
                                            &strings, &mut wanted, table_index, remaps)?
                                    } else if entry_flags & 1 != 0 {
                                        if entry_size < 16 {
                                            return Err("Invalid complex resource entry".into());
                                        }
                                        let parent = u32_at(ty, entry + 8)?;
                                        if parent != 0 && wanted.len() < 512 {
                                            wanted.insert(parent);
                                        }
                                        let count = u32_at(ty, entry + 12)? as usize;
                                        processed_items += count;
                                        if processed_items > 8192 {
                                            return Err(
                                                "Resource inspection budget exceeded".into()
                                            );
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
                                            items.push(json!({"name_id":format!("0x{:08x}",u32_at(ty,at)?),"value":resource_value(ty, at + 4, &strings, &mut wanted, table_index, remaps)?}));
                                        }
                                        json!({"kind":"complex","parent":format!("0x{parent:08x}"),"items":items})
                                    } else {
                                        resource_value(
                                            ty,
                                            value_at,
                                            &strings,
                                            &mut wanted,
                                            table_index,
                                            remaps,
                                        )?
                                    };
                                    if default_config {
                                        values.insert(id, value.clone());
                                    }
                                    let list = variants.entry(id).or_default();
                                    let config = ty[24..20 + config_size]
                                        .iter()
                                        .map(|b| format!("{b:02x}"))
                                        .collect::<String>();
                                    let item = json!({"default":default_config,"configuration_hex":config,"source_table":table_index,"value":value});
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
        }
        if wanted.len() == previous_wanted {
            break;
        }
    }
    let mut selected_values = values.clone();
    let mut incomplete = truncated_variants.clone();
    let mut regional = HashSet::new();
    if let Some(config) = resource_config_hex {
        for (&id, list) in &variants {
            if list.iter().any(|item| {
                item["configuration_hex"]
                    .as_str()
                    .is_none_or(|s| !super::configuration::supported(s))
            }) {
                incomplete.insert(id);
            }
            let best = super::configuration::best_index(list, config);
            if !incomplete.contains(&id) && super::configuration::requires_region_fallback(list, config, best) {
                regional.insert(id);
            }
            if incomplete.contains(&id) || regional.contains(&id) {
                selected_values.remove(&id);
            } else if let Some(index) = best {
                selected_values.insert(id, list[index]["value"].clone());
            } else {
                selected_values.remove(&id);
            }
        }
    }
    let mut resolved_count = 0usize;
    let mut theme_dependent_count = 0usize;
    if let Some(elements) = manifest["elements"].as_array_mut() {
        for element in elements {
            if let Some(refs) = element["resource_references"].as_array_mut() {
                for reference in refs {
                    if let Some(object) = reference.as_object_mut() {
                        for field in [
                            "resolved_default",
                            "selected_value",
                            "selection_error",
                            "selection_match",
                            "unresolved",
                            "variants",
                            "variants_truncated",
                            "requires_theme",
                        ] {
                            object.remove(field);
                        }
                    }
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
                        match resolve_value(id, &values, &mut HashSet::new()) {
                            Ok(value) => {
                                if value["requires_theme"] == true {
                                    reference["requires_theme"] = json!(true);
                                    theme_dependent_count += 1;
                                }
                                reference["resolved_default"] = value;
                                resolved_count += 1;
                            }
                            Err(error) => reference["unresolved"] = json!(error),
                        }
                        if resource_config_hex.is_some() {
                            if regional.contains(&id) {
                                reference["selection_error"] = json!("Cross-region locale fallback is unavailable");
                                continue;
                            }
                            if incomplete.contains(&id) {
                                reference["selection_error"] = json!(
                                    "Unsupported qualifiers or truncated variants prevent a reliable selection"
                                );
                                continue;
                            }
                            if let Some(selected) = variants.get(&id).and_then(|list| {
                                super::configuration::best_index(
                                    list,
                                    resource_config_hex.unwrap_or_default(),
                                )
                                .map(|index| &list[index])
                            }) {
                                let raw = selected["configuration_hex"].as_str().unwrap_or("");
                                reference["selection_match"] = json!(if raw
                                    .eq_ignore_ascii_case(resource_config_hex.unwrap_or_default())
                                {
                                    "exact"
                                } else if selected["default"] == true {
                                    "default_fallback"
                                } else {
                                    "compatible"
                                });
                            }
                            match resolve_value(id, &selected_values, &mut HashSet::new()) {
                                Ok(value) => reference["selected_value"] = value,
                                Err(error) => reference["selection_error"] = json!(error),
                            }
                        }
                    }
                }
            }
        }
    }
    manifest["resource_resolution"] = json!({"resolved_count":resolved_count,"theme_dependent_count":theme_dependent_count,"requested_configuration_hex":resource_config_hex,"table_count":tables.len(),"package_mappings":remaps.iter().map(|m| json!({"table":m.table,"from":m.from,"to":m.to})).collect::<Vec<_>>(),"package_mapping_issues":auto_remap_issues,"scope":"Selection supports MCC, MNC, two-letter language with optional exact two-letter region (no cross-region fallback), grammatical gender, layout direction, screen size and aspect, smallest width dp, width and height dp, round screen, color mode, orientation, UI mode, density, touch, keyboard and navigation visibility and type, pixel dimensions and SDK version only; unsupported qualifiers prevent selected_value. Package mappings may be inferred by library name from supplied table IDs or supplied explicitly; runtime assignments are not discovered. Later supplied tables break ties, not Android RRO precedence; Sparse and 16-bit indices and compact scalar entries are supported. Overlay policy is not applied."});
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
    fn typed_colors_and_floats_resolve_through_aliases_and_configured_selection() {
        for (kind,bits,key,expected) in [
            (0x1cu8,0x80123456u32,"color_argb",json!("#80123456")),
            (4,1.5f32.to_bits(),"float",json!(1.5)),
        ] {
            let default = type_chunk(&[],&[scalar(1,0x7f010001),scalar(kind,bits)]);
            let regional = type_chunk(b"\0\0\0\0en\0\0",&[scalar(1,0x7f010001),scalar(kind,bits)]);
            let table = table_with_types(&[default,regional]);
            let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
            resolve_with_config(&table,&mut manifest,Some("00000000656e0000")).unwrap();
            let reference = &manifest["elements"][0]["resource_references"][0];
            assert_eq!(reference["resolved_default"][key],expected);
            assert_eq!(reference["selected_value"][key],expected);
            assert_eq!(reference["resolved_default"]["bits"],format!("0x{bits:08x}"));
            assert!(reference["unresolved"].is_null());
        }
    }

    #[test]
    fn resolved_theme_attribute_aliases_are_counted_as_theme_dependent() {
        let table = table_with_types(&[type_chunk(&[],&[
            scalar(1,0x7f010001),scalar(2,0x01010000)
        ])]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(&table,&mut manifest).unwrap();
        assert_eq!(manifest["resource_resolution"]["theme_dependent_count"],1);
        let reference = &manifest["elements"][0]["resource_references"][0];
        assert_eq!(reference["requires_theme"],true);
        assert_eq!(reference["resolved_default"]["theme_attribute"],"0x01010000");
        let concrete = table_with_types(&[type_chunk(&[],&[
            scalar(1,0x7f010001),scalar(0x10,42)
        ])]);
        resolve(&concrete,&mut manifest).unwrap();
        assert_eq!(manifest["resource_resolution"]["theme_dependent_count"],0);
        let reference = &manifest["elements"][0]["resource_references"][0];
        assert!(reference["requires_theme"].is_null());
        assert_eq!(reference["resolved_default"],42);
    }

    #[test]
    fn explicit_null_resources_remain_distinct_from_missing_references() {
        for (data,expected) in [(0u32,"undefined"),(1,"empty")] {
            let table = table_with_types(&[type_chunk(&[],&[
                scalar(1,0x7f010001),scalar(0,data)
            ])]);
            let mut manifest = json!({"elements":[{"resource_references":[
                {"id":"0x7f010000"},{"id":"0x7f010002"}
            ]}]});
            resolve(&table,&mut manifest).unwrap();
            let refs = manifest["elements"][0]["resource_references"].as_array().unwrap();
            assert_eq!(refs[0]["resolved_default"]["null_kind"],expected);
            assert!(refs[0]["unresolved"].is_null());
            assert!(refs[1]["unresolved"].is_string());
        }
        let mut wanted = HashSet::new();
        assert_eq!(decode_value(0,2,&[],&mut wanted,0,&[]).unwrap()["unsupported"],true);
    }

    #[test]
    fn dimensions_and_fractions_select_regional_values_through_aliases() {
        for (kind,default_bits,regional_bits,unit,default_value,regional_value) in [
            (5u8,0x00001001u32,0x00001801u32,"dp",16.0,24.0),
            (6,0x00004010,0x00006010,"fraction",0.5,0.75),
        ] {
            let table = table_with_types(&[
                type_chunk(&[],&[scalar(1,0x7f010001),scalar(kind,default_bits)]),
                type_chunk(b"\0\0\0\0en\0\0",&[scalar(1,0x7f010001),scalar(kind,regional_bits)]),
            ]);
            let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
            resolve_with_config(&table,&mut manifest,Some("00000000656e0000")).unwrap();
            let resource = &manifest["elements"][0]["resource_references"][0];
            assert_eq!(resource["resolved_default"]["value"],default_value);
            assert_eq!(resource["selected_value"]["value"],regional_value);
            manifest["elements"][0]["resource_references"][0]["id"] = json!("0x7f010001");
            resolve_with_config(&table,&mut manifest,Some("00000000656e0000")).unwrap();
            let direct = &manifest["elements"][0]["resource_references"][0];
            assert_eq!(direct["resolved_default"]["value"],default_value);
            assert_eq!(direct["selected_value"]["value"],regional_value);
            assert_eq!(direct["resolved_default"]["unit"],unit);
            assert_eq!(direct["resolved_default"]["bits"],format!("0x{default_bits:08x}"));
        }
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
        let mut selected = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_with_config(&table, &mut selected, Some("656e0000")).unwrap();
        assert_eq!(
            selected["elements"][0]["resource_references"][0]["selected_value"],
            42
        );
        assert_eq!(
            selected["elements"][0]["resource_references"][0]["selection_match"],
            "exact"
        );
        resolve_with_config(&table, &mut selected, Some("01020304")).unwrap();
        assert_eq!(
            selected["elements"][0]["resource_references"][0]["selected_value"],
            "Demo"
        );
        assert_eq!(
            selected["elements"][0]["resource_references"][0]["selection_match"],
            "default_fallback"
        );
        let cyclic = type_chunk(&[], &[scalar(1, 0x7f010001), scalar(1, 0x7f010000)]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(&table_with_types(&[cyclic]), &mut manifest).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["unresolved"],
            "Alias or style inheritance cycle"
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
    #[test]
    fn inherits_style_items_and_child_overrides_parent() {
        fn style(parent: u32, items: &[(u32, u32)]) -> Vec<u8> {
            let mut bag = vec![0; 16];
            bag[..2].copy_from_slice(&16u16.to_le_bytes());
            bag[2..4].copy_from_slice(&1u16.to_le_bytes());
            bag[8..12].copy_from_slice(&parent.to_le_bytes());
            bag[12..16].copy_from_slice(&(items.len() as u32).to_le_bytes());
            for (name, value) in items {
                bag.extend_from_slice(&name.to_le_bytes());
                bag.extend_from_slice(&8u16.to_le_bytes());
                bag.extend_from_slice(&[0, 0x10]);
                bag.extend_from_slice(&value.to_le_bytes());
            }
            bag
        }
        let child = style(0x7f010001, &[(1, 9)]);
        let parent = style(0, &[(1, 2), (2, 3)]);
        let table = table_with_types(&[type_chunk(&[], &[child, parent])]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve(&table, &mut manifest).unwrap();
        let merged =
            &manifest["elements"][0]["resource_references"][0]["resolved_default"]["merged_items"];
        assert_eq!(merged[0]["value"], 9);
        assert_eq!(merged[1]["value"], 3);
        let cyclic = table_with_types(&[type_chunk(&[], &[style(0x7f010000, &[])])]);
        resolve(&cyclic, &mut manifest).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["unresolved"],
            "Alias or style inheritance cycle"
        );
    }
    #[test]
    fn resolves_parent_across_supplied_tables_and_applies_order() {
        let child = type_chunk(&[], &[scalar(1, 0x01010000)]);
        let base = table_with_types(&[child]);
        let mut framework = sample_table();
        framework[60..64].copy_from_slice(&1u32.to_le_bytes());
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_tables(&[&base, &framework], &mut manifest, None).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        let mut overlay = sample_table();
        let at = overlay.windows(4).position(|w| w == b"Demo").unwrap();
        overlay[at..at + 4].copy_from_slice(b"Test");
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_tables(&[&sample_table(), &overlay], &mut manifest, Some("")).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["selected_value"],
            "Test"
        );
        resolve_tables(
            &[&sample_table(), &overlay, &sample_table()],
            &mut manifest,
            Some(""),
        )
        .unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["selected_value"],
            "Demo"
        );
    }
    #[test]
    fn remaps_dynamic_references_only_with_explicit_table_mapping() {
        let base = table_with_types(&[type_chunk(&[], &[scalar(7, 0x02010000)])]);
        let mut framework = sample_table();
        framework[60..64].copy_from_slice(&1u32.to_le_bytes());
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_tables_mapped(&[&base, &framework], &mut manifest, None, &[]).unwrap();
        assert!(manifest["elements"][0]["resource_references"][0]["resolved_default"].is_null());
        let remap = PackageRemap {
            table: 0,
            from: 2,
            to: 1,
        };
        resolve_tables_mapped(&[&base, &framework], &mut manifest, None, &[remap.clone()]).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        assert!(
            resolve_tables_mapped(
                &[&base, &framework],
                &mut manifest,
                None,
                &[remap.clone(), remap]
            )
            .is_err()
        );
    }
    #[test]
    fn discovers_dynamic_library_names_and_refuses_ambiguity() {
        fn set_name(table: &mut [u8], value: &str) {
            let start = 52 + 12;
            for (index, unit) in value.encode_utf16().enumerate() {
                table[start + index * 2..start + index * 2 + 2]
                    .copy_from_slice(&unit.to_le_bytes());
            }
        }
        let mut base = table_with_types(&[type_chunk(&[], &[scalar(7, 0x02010000)])]);
        let mut lib = vec![0u8; 272];
        lib[..2].copy_from_slice(&0x203u16.to_le_bytes());
        lib[2..4].copy_from_slice(&12u16.to_le_bytes());
        lib[4..8].copy_from_slice(&272u32.to_le_bytes());
        lib[8..12].copy_from_slice(&1u32.to_le_bytes());
        lib[12..16].copy_from_slice(&2u32.to_le_bytes());
        for (index, unit) in "android".encode_utf16().enumerate() {
            lib[16 + index * 2..18 + index * 2].copy_from_slice(&unit.to_le_bytes());
        }
        base.extend(lib);
        let len = base.len() as u32;
        base[4..8].copy_from_slice(&len.to_le_bytes());
        base[56..60].copy_from_slice(&(len - 52).to_le_bytes());
        let mut framework = sample_table();
        framework[60..64].copy_from_slice(&1u32.to_le_bytes());
        set_name(&mut framework, "android");
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_tables_mapped(&[&base, &framework], &mut manifest, None, &[]).unwrap();
        assert_eq!(
            manifest["elements"][0]["resource_references"][0]["resolved_default"],
            "Demo"
        );
        let mut conflicting = framework.clone();
        conflicting[60..64].copy_from_slice(&3u32.to_le_bytes());
        resolve_tables_mapped(&[&base, &framework, &conflicting], &mut manifest, None, &[])
            .unwrap();
        assert!(manifest["elements"][0]["resource_references"][0]["resolved_default"].is_null());
        assert!(
            manifest["resource_resolution"]["package_mapping_issues"][0]
                .as_str()
                .unwrap()
                .contains("ambiguous")
        );
    }
    #[test]
    fn sparse_compact_alias_resolves_high_id_without_expanding_gaps() {
        let mut alias = vec![0, 0, 8, 1];
        alias.extend(0x7f01fffeu32.to_le_bytes());
        let mut ty = type_chunk(&[], &[alias, vec![5, 0, 8, 3, 0, 0, 0, 0]]);
        ty[9] = 1;
        ty[24..32].copy_from_slice(&[4, 0, 0, 0, 254, 255, 2, 0]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010004"},{"id":"0x7f010005"}]}]});
        resolve(&table_with_types(&[ty.clone()]), &mut manifest).unwrap();
        let refs = &manifest["elements"][0]["resource_references"];
        assert_eq!(refs[0]["resolved_default"], "Demo");
        assert!(refs[1]["resolved_default"].is_null());
        ty[28..30].copy_from_slice(&4u16.to_le_bytes());
        assert!(resolve(&table_with_types(&[ty]), &mut manifest).is_err());
    }

    #[test]
    fn offset16_skips_absent_entries_and_checks_compact_bounds() {
        let mut ty = type_chunk(&[], &[scalar(0x10, 5), scalar(0x10, 19)]);
        ty[9] = 2;
        ty[24..28].copy_from_slice(&[255, 255, 4, 0]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"},{"id":"0x7f010001"}]}]});
        resolve(&table_with_types(&[ty.clone()]), &mut manifest).unwrap();
        let refs = &manifest["elements"][0]["resource_references"];
        assert!(refs[0]["resolved_default"].is_null());
        assert_eq!(refs[1]["resolved_default"], 19);
        ty[26] = 8;
        assert!(resolve(&table_with_types(&[ty.clone()]), &mut manifest).is_err());
        ty[26] = 4;
        ty[50] = 9;
        assert!(resolve(&table_with_types(&[ty]), &mut manifest).is_err());
        assert!(EntryIndex::new(&[0; 4], 0, 4, 3, 2).is_err());
        assert!(EntryIndex::new(&[0; 4], 0, 4, 1, 3).is_err());
    }

    #[test]
    fn exact_region_wins_and_unrelated_resources_keep_their_default() {
        let table = table_with_types(&[
            type_chunk(&[], &[scalar(3, 0), scalar(0x10, 42)]),
            type_chunk(b"\0\0\0\0es\0\0", &[scalar(0x10, 1)]),
            type_chunk(b"\0\0\0\0esEC", &[scalar(0x10, 2)]),
            type_chunk(b"\0\0\0\0esMX", &[scalar(0x10, 3)]),
        ]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"},{"id":"0x7f010001"}]}]});
        for (config, expected) in [("0000000065734543", 2), ("0000000065734d58", 3)] {
            resolve_tables_mapped(&[&table], &mut manifest, Some(config), &[]).unwrap();
            assert_eq!(manifest["elements"][0]["resource_references"][0]["selected_value"],expected);
        }
        resolve_tables_mapped(&[&table], &mut manifest, Some("0000000065735045"), &[]).unwrap();
        let refs = &manifest["elements"][0]["resource_references"];
        assert!(refs[0]["selected_value"].is_null());
        assert!(refs[0]["selection_error"].as_str().unwrap().contains("Cross-region"));
        assert_eq!(refs[1]["selected_value"],42);
    }

    #[test]
    fn unsupported_qualifiers_do_not_produce_a_guess() {
        let mut locale = [0u8; 8];
        locale[4] = b'e';
        locale[5] = b'n';
        locale[6] = b'U';
        locale[7] = b's';
        let table = table_with_types(&[
            type_chunk(&[], &[scalar(3, 0)]),
            type_chunk(&locale, &[scalar(0x10, 5)]),
        ]);
        let mut manifest = json!({"elements":[{"resource_references":[{"id":"0x7f010000"}]}]});
        resolve_tables_mapped(&[&table], &mut manifest, Some(""), &[]).unwrap();
        let reference = &manifest["elements"][0]["resource_references"][0];
        assert!(reference["selected_value"].is_null());
        assert!(
            reference["selection_error"]
                .as_str()
                .unwrap()
                .contains("Unsupported")
        );
        assert_eq!(reference["resolved_default"], "Demo");
    }
}

#[test]
fn resource_floats_preserve_special_values_and_original_bits() {
    let mut wanted = HashSet::new();
    for (bits, expected) in [(0x7fc12345u32,"NaN"),(0x7f800000,"Infinity"),(0xff800000,"-Infinity")] {
        let value = decode_value(4,bits,&[],&mut wanted,0,&[]).unwrap();
        assert_eq!(value["float"],expected);
        assert_eq!(value["bits"],format!("0x{bits:08x}"));
        assert!(value["unsupported"].is_null());
    }
    let value = decode_value(4,1.5f32.to_bits(),&[],&mut wanted,0,&[]).unwrap();
    assert_eq!(value["float"],1.5);
    let zero = decode_value(4,(-0.0f32).to_bits(),&[],&mut wanted,0,&[]).unwrap();
    assert_eq!(zero["bits"],"0x80000000");
}

#[test]
fn resource_colors_preserve_compiled_argb_values_and_source_encoding() {
    let mut wanted = HashSet::new();
    for (kind,bits,encoding) in [
        (0x1cu8,0x80123456u32,"ARGB8"),(0x1d,0xff123456,"RGB8"),
        (0x1e,0x88aabbcc,"ARGB4"),(0x1f,0xffaabbcc,"RGB4"),
    ] {
        let value = decode_value(kind,bits,&[],&mut wanted,0,&[]).unwrap();
        assert_eq!(value["color_argb"],format!("#{bits:08x}"));
        assert_eq!(value["encoding"],encoding);
        assert_eq!(value["bits"],format!("0x{bits:08x}"));
        assert!(value["unsupported"].is_null());
    }
    assert!(wanted.is_empty());
}

#[test]
fn complex_resources_preserve_units_sign_and_radix() {
    let mut wanted = HashSet::new();
    for (kind,bits,number,unit) in [
        (5u8,0x00001001u32,16.0,"dp"),
        (5,0xfffff002,-16.0,"sp"),
        (6,0x00004010,0.5,"fraction"),
        (6,0x40000031,0.5,"parent_fraction"),
    ] {
        let value = decode_value(kind,bits,&[],&mut wanted,0,&[]).unwrap();
        assert_eq!(value["value"],number);
        assert_eq!(value["unit"],unit);
    }
    assert_eq!(decode_value(5,15,&[],&mut wanted,0,&[]).unwrap()["unsupported"],true);
}

#[test]
fn resource_value_headers_reject_reserved_bytes_and_invalid_ranges() {
    let valid = [8u8,0,0,0x10,42,0,0,0];
    let mut wanted = HashSet::new();
    assert_eq!(resource_value(&valid,0,&[],&mut wanted,0,&[]).unwrap(),42);
    for index in [0usize,1,2] {
        let mut bad = valid;
        bad[index] = 1;
        assert!(resource_value(&bad,0,&[],&mut wanted,0,&[]).is_err());
    }
    for length in 0..8 {
        assert!(resource_value(&valid[..length],0,&[],&mut wanted,0,&[]).is_err());
    }
    assert!(resource_value(&valid,usize::MAX,&[],&mut wanted,0,&[]).is_err());
}

#[test]
fn theme_attributes_remain_symbolic_and_are_not_resource_aliases() {
    let mut wanted = HashSet::new();
    let plain = decode_value(2,0x01010000,&[],&mut wanted,0,&[]).unwrap();
    assert_eq!(plain["theme_attribute"],"0x01010000");
    assert_eq!(plain["requires_theme"],true);
    let mapping = PackageRemap {table:0,from:2,to:127};
    let mapped = decode_value(8,0x02010000,&[],&mut wanted,0,&[mapping]).unwrap();
    assert_eq!(mapped["theme_attribute"],"0x7f010000");
    assert_eq!(mapped["dynamic_original"],"0x02010000");
    let missing = decode_value(8,0x02010000,&[],&mut wanted,0,&[]).unwrap();
    assert_eq!(missing["package_mapping_unavailable"],true);
    assert!(wanted.is_empty());
}

#[test]
fn style_items_resolve_references_without_discarding_cycles_or_raw_values() {
    let mut values = HashMap::new();
    values.insert(1,json!({"kind":"complex","parent":"0x00000000","items":[
        {"name_id":"0x01010000","value":{"reference":"0x00000002"}},
        {"name_id":"0x01010001","value":{"reference":"0x00000001"}},
        {"name_id":"0x01010002","value":{"reference":"0x00000003"}}
    ]}));
    values.insert(2,json!(24));
    let result = resolve_value(1,&values,&mut HashSet::new()).unwrap();
    assert_eq!(result["resolution_partial"], true);
    assert_eq!(result["unresolved_item_count"], 2);
    let rows = result["merged_items"].as_array().unwrap();
    assert_eq!(rows[0]["resolved_value"],24);
    assert_eq!(rows[0]["value"]["reference"],"0x00000002");
    assert!(rows[1]["resolution_error"].as_str().unwrap().contains("cycle"));
    assert!(rows[2]["resolution_error"].as_str().unwrap().contains("unavailable"));
}

#[test]
fn repeated_style_references_share_one_expansion_budget() {
    let mut values = HashMap::new();
    values.insert(1,json!({"kind":"complex","parent":"0x00000000","items":[
        {"name_id":"0x01010000","value":{"reference":"0x00000002"}},
        {"name_id":"0x01010001","value":{"reference":"0x00000002"}}
    ]}));
    values.insert(2,json!(24));
    let mut remaining = 2;
    let result = resolve_bounded(1,&values,&mut HashSet::new(),&mut remaining).unwrap();
    let items = result["merged_items"].as_array().unwrap();
    assert_eq!(items[0]["resolved_value"],24);
    assert_eq!(items[1]["resolution_error"],"Resource expansion limit exceeded");
    assert_eq!(remaining,0);
    assert!(resolve_bounded(1,&values,&mut HashSet::new(),&mut remaining).is_err());
}

#[test]
fn nested_partial_styles_propagate_to_containing_styles() {
    let values = HashMap::from([
        (1,json!({"kind":"complex","parent":"0x00000000","items":[
            {"name_id":"0x01010000","value":{"reference":"0x00000002"}}
        ]})),
        (2,json!({"kind":"complex","parent":"0x00000000","items":[
            {"name_id":"0x01010001","value":{"reference":"0x00000003"}}
        ]})),
    ]);
    let result = resolve_value(1,&values,&mut HashSet::new()).unwrap();
    assert_eq!(result["resolution_partial"], true);
    assert_eq!(result["unresolved_item_count"], 1);
    assert_eq!(result["merged_items"][0]["resolved_value"]["resolution_partial"], true);
}

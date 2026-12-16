use super::resources::PackageRemap;
use std::collections::{HashMap, HashSet};

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        bytes
            .get(at..at + 2)
            .ok_or("Truncated package metadata")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .ok_or("Truncated package metadata")?
            .try_into()
            .map_err(|_| "Invalid integer")?,
    ))
}
fn chunk(bytes: &[u8], at: usize) -> Result<(u16, usize, usize), String> {
    let kind = u16_at(bytes, at)?;
    let header = u16_at(bytes, at + 2)? as usize;
    let size = u32_at(bytes, at + 4)? as usize;
    if header < 8 || size < header || at.checked_add(size).is_none_or(|end| end > bytes.len()) {
        return Err("Invalid package metadata chunk".into());
    }
    Ok((kind, header, size))
}
fn name(bytes: &[u8], at: usize) -> Result<String, String> {
    let mut units = Vec::new();
    for i in 0..128 {
        let unit = u16_at(bytes, at + i * 2)?;
        if unit == 0 {
            return String::from_utf16(&units).map_err(|_| "Invalid UTF-16 package name".into());
        }
        units.push(unit);
    }
    Err("Unterminated package name".into())
}

pub fn discover(
    tables: &[&[u8]],
    manual: &[PackageRemap],
) -> Result<(Vec<PackageRemap>, Vec<String>), String> {
    let mut packages: HashMap<String, HashSet<u8>> = HashMap::new();
    let mut libraries = Vec::new();
    for (table_index, table) in tables.iter().enumerate() {
        let (_, root_header, root_size) = chunk(table, 0)?;
        let mut pos = root_header;
        let mut chunks = 0usize;
        while pos < root_size {
            let (kind, header, size) = chunk(table, pos)?;
            chunks += 1;
            if chunks > 4096 {
                return Err("Package metadata chunk limit exceeded".into());
            }
            if kind == 0x200 {
                let part = &table[pos..pos + size];
                if header < 284 {
                    return Err("Invalid package header".into());
                }
                let id = u32_at(part, 8)?;
                let package_name = name(part, 12)?;
                if id > 0 && id <= 255 && !package_name.is_empty() {
                    packages.entry(package_name).or_default().insert(id as u8);
                }
                let mut inner = header;
                while inner < part.len() {
                    let (child_kind, child_header, child_size) = chunk(part, inner)?;
                    chunks += 1;
                    if chunks > 4096 {
                        return Err("Package metadata chunk limit exceeded".into());
                    }
                    if child_kind == 0x203 {
                        let child = &part[inner..inner + child_size];
                        if child_header < 12 {
                            return Err("Invalid library metadata header".into());
                        }
                        let count = u32_at(child, 8)? as usize;
                        if count > 256
                            || child_header
                                .checked_add(count * 260)
                                .is_none_or(|end| end > child.len())
                        {
                            return Err("Invalid library metadata entries".into());
                        }
                        for i in 0..count {
                            let at = child_header + i * 260;
                            let from = u32_at(child, at)?;
                            if from == 0 || from > 255 {
                                return Err("Invalid library package ID".into());
                            }
                            libraries.push((table_index, from as u8, name(child, at + 4)?));
                            if libraries.len() > 1024 {
                                return Err("Library metadata limit exceeded".into());
                            }
                        }
                    }
                    inner += child_size;
                }
            }
            pos += size;
        }
    }
    let mut inferred: HashMap<(usize, u8), HashSet<u8>> = HashMap::new();
    let mut unresolved_keys = HashSet::new();
    let mut issues = Vec::new();
    for (table, from, library) in libraries {
        if manual.iter().any(|m| m.table == table && m.from == from) {
            continue;
        }
        if let Some(ids) = packages.get(&library) {
            inferred.entry((table, from)).or_default().extend(ids);
        } else {
            unresolved_keys.insert((table, from));
            issues.push(format!(
                "Table {table}: library {library} is not present in supplied resource tables"
            ));
        }
    }
    let mut result = manual.to_vec();
    for ((table, from), ids) in inferred {
        if unresolved_keys.contains(&(table, from)) {
            issues.push(format!(
                "Table {table}: package {from} has unresolved library names"
            ));
        } else if ids.len() == 1 {
            result.push(PackageRemap {
                table,
                from,
                to: *ids.iter().next().ok_or("Missing package ID")?,
            });
        } else {
            issues.push(format!(
                "Table {table}: package {from} has ambiguous targets"
            ));
        }
    }
    result.sort_by_key(|m| (m.table, m.from));
    if result.len() > 64 {
        return Err("Dynamic package mapping limit exceeded".into());
    }
    issues.sort();
    Ok((result, issues))
}

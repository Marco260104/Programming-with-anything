use super::{u16_at, u32_at, uleb};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn signed_count(bytes: &[u8], cursor: &mut usize) -> Result<i32, String> {
    let mut value = 0i64;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*cursor).ok_or("Truncated handler count")?;
        *cursor += 1;
        value |= i64::from(byte & 127) << shift;
        if byte & 128 == 0 {
            if byte & 64 != 0 {
                value |= -1i64 << (shift + 7);
            }
            return i32::try_from(value).map_err(|_| "Handler count overflow".into());
        }
    }
    Err("Invalid handler count".into())
}

pub(super) fn parse(
    bytes: &[u8],
    header: &[u8],
    code: usize,
    body: &Value,
) -> Result<Value, String> {
    let tries = usize::from(u16_at(bytes, code + 6)?);
    if tries > 64 {
        return Err("More than 64 try ranges".into());
    }
    let units = u32_at(bytes, code + 12)?;
    let end = code + 16 + units as usize * 2;
    if units % 2 != 0 && u16_at(bytes, end)? != 0 {
        return Err("Invalid try padding".into());
    }
    let table = end + (units as usize % 2) * 2;
    let base = table + tries * 8;
    let mut cursor = base;
    let count = uleb(bytes, &mut cursor)?;
    if !(1..=64).contains(&count) {
        return Err("Invalid or excessive handler list".into());
    }
    let starts: BTreeSet<_> = body["instructions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["offset_code_units"].as_u64().map(|n| n as u32))
        .collect();
    let decoded = body["decoded_all"] == true;
    let valid = |pc| pc < units && (!decoded || starts.contains(&pc));
    let mut offsets = BTreeSet::new();
    let mut handlers = Vec::new();
    let mut remaining = 128;
    for _ in 0..count {
        let offset = cursor - base;
        offsets.insert(offset);
        let size = signed_count(bytes, &mut cursor)?;
        let total = size.unsigned_abs() + u32::from(size <= 0);
        if total > remaining {
            return Err("Catch clauses exceed inspection limit".into());
        }
        remaining -= total;
        let mut clauses = Vec::new();
        for i in 0..total {
            let mut clause = if i < size.unsigned_abs() {
                let index = uleb(bytes, &mut cursor)?;
                let ty = super::super::dex_refs::resolve(bytes, header, "type", index)?;
                json!({"type_index":index, "descriptor":ty["descriptor"]})
            } else {
                json!({"catch_all":true})
            };
            let target = uleb(bytes, &mut cursor)?;
            if !valid(target) {
                return Err("Invalid catch destination".into());
            }
            clause["target_code_units"] = json!(target);
            clauses.push(clause);
        }
        handlers.push(json!({"offset_bytes":offset,"clauses":clauses}));
    }
    let mut ranges = Vec::new();
    let mut previous = 0;
    for i in 0..tries {
        let at = table + i * 8;
        let start = u32_at(bytes, at)?;
        let stop = start
            .checked_add(u32::from(u16_at(bytes, at + 4)?))
            .ok_or("Try range overflow")?;
        let offset = usize::from(u16_at(bytes, at + 6)?);
        if start < previous || !valid(start) || stop <= start || (stop != units && !valid(stop)) {
            return Err("Invalid or overlapping try range".into());
        }
        if !offsets.contains(&offset) {
            return Err("Invalid catch handler offset".into());
        }
        ranges.push(json!({"start_code_units":start,"end_exclusive_code_units":stop,"handler_offset_bytes":offset}));
        previous = stop;
    }
    Ok(json!({"ranges":ranges,"handlers":handlers,"instruction_boundaries_checked":decoded}))
}

pub(super) fn render(table: &Value, code: &[(usize, String)]) -> Option<Vec<String>> {
    let [range] = table["ranges"].as_array()?.as_slice() else {
        return None;
    };
    let [handler] = table["handlers"].as_array()?.as_slice() else {
        return None;
    };
    let index = |offset: &Value| {
        code.iter()
            .position(|(pc, _)| Some(*pc as u64) == offset.as_u64())
    };
    let start = index(&range["start_code_units"])?;
    let end = index(&range["end_exclusive_code_units"])?;
    let clauses = handler["clauses"].as_array()?;
    let mut destinations = clauses
        .iter()
        .map(|c| index(&c["target_code_units"]))
        .collect::<Option<Vec<_>>>()?;
    destinations.sort_unstable();
    destinations.dedup();
    let first = *destinations.first()?;
    if first < end || clauses.len() > 8 {
        return None;
    }
    let terminal = |line: &str| line.starts_with("return") || line.starts_with("throw ");
    for (i, (_, line)) in code.iter().enumerate() {
        let boundary = destinations.contains(&(i + 1)) || i + 1 == code.len();
        if terminal(line) != boundary
            || (line.contains("caught_exception") && !destinations.contains(&i))
        {
            return None;
        }
    }
    let mut lines = Vec::new();
    for (_, line) in &code[..start] {
        lines.push(line.clone());
    }
    lines.push("try {".into());
    for (_, line) in &code[start..end] {
        lines.push(format!("    {line}"));
    }
    lines.push("}".into());
    for clause in clauses {
        let target = index(&clause["target_code_units"])?;
        let stop = destinations
            .iter()
            .copied()
            .find(|&n| n > target)
            .unwrap_or(code.len());
        let kind = if clause["catch_all"] == true {
            "*".to_owned()
        } else {
            serde_json::to_string(clause["descriptor"].as_str()?).ok()?
        };
        lines.push(format!("catch ({kind} caught_exception) {{"));
        for (_, line) in &code[target..stop] {
            lines.push(format!("    {line}"));
        }
        lines.push("}".into());
    }
    for (_, line) in &code[end..first] {
        lines.push(line.clone());
    }
    Some(lines)
}

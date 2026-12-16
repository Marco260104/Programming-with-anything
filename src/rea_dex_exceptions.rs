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

struct Region {
    start: usize,
    end: usize,
    catches: Vec<(String, usize)>,
}

struct Renderer<'a> {
    code: &'a [(usize, String)],
    regions: Vec<Region>,
    destinations: BTreeSet<usize>,
    active: BTreeSet<usize>,
    visited: BTreeSet<usize>,
    lines: Vec<String>,
}

impl Renderer<'_> {
    fn block(&mut self, start: usize, depth: usize) -> Option<()> {
        if depth > 4 || !self.active.insert(start) {
            return None;
        }
        self.visited.insert(start);
        let stop = self
            .destinations
            .range(start + 1..)
            .next()
            .copied()
            .unwrap_or(self.code.len());
        let indent = "    ".repeat(depth);
        let mut pc = start;
        while pc < stop {
            if self.lines.len() >= 192 {
                return None;
            }
            if let Some(region) = self.regions.iter().find(|region| region.start == pc) {
                if region.end > stop {
                    return None;
                }
                self.lines.push(format!("{indent}try {{"));
                for (_, line) in &self.code[pc..region.end] {
                    self.lines.push(format!("{indent}    {line}"));
                }
                self.lines.push(format!("{indent}}}"));
                pc = region.end;
                for (kind, target) in region.catches.clone() {
                    self.lines
                        .push(format!("{indent}catch ({kind} caught_exception) {{"));
                    self.block(target, depth + 1)?;
                    self.lines.push(format!("{indent}}}"));
                }
            } else {
                self.lines.push(format!("{indent}{}", self.code[pc].1));
                pc += 1;
            }
        }
        self.active.remove(&start);
        (self.lines.len() <= 192).then_some(())
    }
}

pub(super) fn render(table: &Value, code: &[(usize, String)]) -> Option<Vec<String>> {
    let index = |offset: &Value| {
        code.iter()
            .position(|(pc, _)| Some(*pc as u64) == offset.as_u64())
    };
    let handlers = table["handlers"].as_array()?;
    let mut destinations = BTreeSet::new();
    let mut regions = Vec::new();
    let mut remaining = 32usize;
    for range in table["ranges"].as_array()? {
        let start = index(&range["start_code_units"])?;
        let end = index(&range["end_exclusive_code_units"])?;
        if end <= start {
            return None;
        }
        let handler = handlers
            .iter()
            .find(|h| h["offset_bytes"] == range["handler_offset_bytes"])?;
        let clauses = handler["clauses"].as_array()?;
        remaining = remaining.checked_sub(clauses.len())?;
        let mut catches = Vec::new();
        for clause in clauses {
            let target = index(&clause["target_code_units"])?;
            if target == 0 {
                return None;
            }
            destinations.insert(target);
            let kind = if clause["catch_all"] == true {
                "*".to_owned()
            } else {
                serde_json::to_string(clause["descriptor"].as_str()?).ok()?
            };
            catches.push((kind, target));
        }
        regions.push(Region {
            start,
            end,
            catches,
        });
    }
    for (i, (_, line)) in code.iter().enumerate() {
        let boundary = destinations.contains(&(i + 1)) || i + 1 == code.len();
        let terminal = line.starts_with("return") || line.starts_with("throw ");
        if terminal != boundary || (line.ends_with(" = caught_exception;") && !destinations.contains(&i))
        {
            return None;
        }
    }
    let mut renderer = Renderer {
        code,
        regions,
        destinations,
        active: BTreeSet::new(),
        visited: BTreeSet::new(),
        lines: Vec::new(),
    };
    renderer.block(0, 0)?;
    (renderer.visited.len() == renderer.destinations.len() + 1).then_some(renderer.lines)
}

pub(super) fn labeled(
    table: &Value,
    body: &Value,
    code: &[(usize, String)],
) -> Option<Vec<String>> {
    let instructions = body["instructions"].as_array()?;
    let units = body["instruction_code_units"].as_u64()? as usize;
    let mut labels = BTreeSet::new();
    let mut catches = BTreeSet::new();
    let mut lines = Vec::new();
    let mut edges = vec![Vec::new(); code.len()];
    let index = |target: usize| code.binary_search_by_key(&target, |item| item.0).ok();
    for range in table["ranges"].as_array()? {
        let start = range["start_code_units"].as_u64()? as usize;
        let end = range["end_exclusive_code_units"].as_u64()? as usize;
        let handler = table["handlers"]
            .as_array()?
            .iter()
            .find(|h| h["offset_bytes"] == range["handler_offset_bytes"])?;
        labels.extend([start, end]);
        for clause in handler["clauses"].as_array()? {
            if lines.len() >= 32 {
                return None;
            }
            let target = clause["target_code_units"].as_u64()? as usize;
            if target == 0 {
                return None;
            }
            let kind = if clause["catch_all"] == true {
                "*".to_owned()
            } else {
                serde_json::to_string(clause["descriptor"].as_str()?).ok()?
            };
            let destination = index(target)?;
            for (i, (pc, _)) in code.iter().enumerate() {
                if (start..end).contains(pc) {
                    edges[i].push(destination);
                }
            }
            labels.insert(target);
            catches.insert(target);
            lines.push(format!(
                "protect [L{start}, L{end}) catch {kind} -> L{target};"
            ));
        }
    }
    for (i, (pc, _)) in code.iter().enumerate() {
        let item = instructions.get(i)?;
        let op = item["instruction"].as_str()?.split_whitespace().next()?;
        if op == "move-exception" && !catches.contains(pc) {
            return None;
        }
        if let Some(target) = item["target_code_units"].as_u64() {
            let target = target as usize;
            if catches.contains(&target) {
                return None;
            }
            labels.insert(target);
            edges[i].push(index(target)?);
        }
        if let Some(cases) = item["switch"]["cases"].as_array() {
            let default = item["switch"]["default_code_units"].as_u64()?;
            for target in cases.iter().map(|case| case["target_code_units"].as_u64())
                .chain(std::iter::once(Some(default))) {
                let target = usize::try_from(target?).ok()?;
                if catches.contains(&target) {return None;}
                labels.insert(target);
                edges[i].push(index(target)?);
            }
        }
        if !op.starts_with("return") && !matches!(op, "throw" | "goto") {
            if catches.contains(&code.get(i + 1)?.0) {
                return None;
            }
            edges[i].push(i + 1);
        }
    }
    let mut work = vec![0usize];
    let mut visited = BTreeSet::new();
    while let Some(i) = work.pop() {
        if visited.insert(i) {
            work.extend(edges.get(i)?);
        }
    }
    if visited.len() != code.len() {
        return None;
    }
    for (pc, line) in code {
        if labels.contains(pc) {
            lines.push(format!("L{pc}:"));
        }
        lines.push(line.clone());
    }
    if labels.contains(&units) {
        lines.push(format!("L{units}:"));
    }
    Some(lines)
}

#[test]
fn labeled_exception_flow_includes_switch_case_edges() {
    let table = json!({"ranges":[{"start_code_units":0,"end_exclusive_code_units":3,"handler_offset_bytes":1}],
        "handlers":[{"offset_bytes":1,"clauses":[{"catch_all":true,"target_code_units":5}]}]});
    let body = json!({"instruction_code_units":7,"instructions":[
        {"instruction":"packed-switch v0, payload@8","switch":{"default_code_units":3,"cases":[{"key":1,"target_code_units":4}]}},
        {"instruction":"return-void"},{"instruction":"return-void"},
        {"instruction":"move-exception v0"},{"instruction":"return-void"}
    ]});
    let code = vec![(0,"switch (v0) { case 1: goto L4; default: goto L3; }".into()),
        (3,"return;".into()),(4,"return;".into()),(5,"v0 = exception;".into()),(6,"return;".into())];
    let lines = labeled(&table,&body,&code).unwrap();
    assert!(lines.iter().any(|line| line == "L4:"));
    assert!(lines.iter().any(|line| line == "L3:"));
    let mut invalid = body;
    invalid["instructions"][0]["switch"]["cases"][0]["target_code_units"] = json!(5);
    assert!(labeled(&table,&invalid,&code).is_none());
}

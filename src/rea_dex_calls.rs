use super::super::dex_refs;

fn result_kind(descriptor: &str) -> Option<u8> {
    match descriptor {
        "V" => Some(0),
        "J" | "D" => Some(0x0b),
        "Z" | "B" | "C" | "S" | "I" | "F" => Some(0x0a),
        s if s.starts_with('L') && s.ends_with(';') && s.len() > 2 => Some(0x0c),
        s if s.starts_with('[') => {
            let element = s.trim_start_matches('[');
            if s.len() - element.len() > 255 || result_kind(element)? == 0 {
                return None;
            }
            Some(0x0c)
        }
        _ => None,
    }
}

pub(super) fn statement(
    bytes: &[u8],
    method: u16,
    dispatch: &str,
    registers: &[u16],
    budget: &mut usize,
) -> Option<(String, u8)> {
    let target = dex_refs::resolve(bytes, bytes, "method", method.into()).ok()?;
    let signature = &target["prototype"];
    let kind = result_kind(signature["return_type"].as_str()?)?;
    let dispatch = dispatch.strip_suffix("/range").unwrap_or(dispatch);
    let mut words = registers.iter().copied();
    let mut args = Vec::new();
    if dispatch != "invoke-static" {
        args.push(format!("this=v{}", words.next()?));
    }
    for parameter in signature["parameters"].as_array()? {
        let reg = words.next()?;
        match result_kind(parameter.as_str()?)? {
            0 => return None,
            0x0b => {
                let high = words.next()?;
                if high != reg.checked_add(1)? {
                    return None;
                }
                args.push(format!("wide(v{reg}, v{high})"));
            }
            _ => args.push(format!("v{reg}")),
        }
    }
    if words.next().is_some() {
        return None;
    }
    let prefix = if kind == 0 { "" } else { "result = " };
    let line = format!(
        "{prefix}{dispatch} method@{method}[{}, {}]({});",
        target["class"],
        target["name"],
        args.join(", ")
    );
    *budget = budget.checked_sub(line.len())?;
    Some((line, kind))
}

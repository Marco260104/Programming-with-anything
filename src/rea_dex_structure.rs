use serde_json::{Value, json};

fn type_width(descriptor: &str) -> Option<u16> {
    match descriptor.trim_start_matches('[') {
        "J" | "D" if !descriptor.starts_with('[') => Some(2),
        "Z" | "B" | "C" | "S" | "I" | "F" | "J" | "D" => Some(1),
        object if object.starts_with('L') && object.ends_with(';') && object.len() > 2 => Some(1),
        _ => None,
    }
}

pub(super) fn parameter_layout(
    identity: &Value,
    is_static: bool,
    registers: u16,
    incoming: u16,
) -> Result<Value, &'static str> {
    let prototype = &identity["prototype"];
    let mut next = registers
        .checked_sub(incoming)
        .ok_or("Invalid DEX incoming register count")?;
    let mut slots = Vec::new();
    let mut add = |descriptor: &str, parameter: Option<usize>| -> Result<(), &'static str> {
        let width = type_width(descriptor).ok_or("Invalid DEX parameter descriptor")?;
        let end = next
            .checked_add(width)
            .filter(|end| *end <= registers)
            .ok_or("DEX prototype does not fit incoming registers")?;
        slots.push(
            json!({"parameter_index": parameter, "receiver": parameter.is_none(),
            "descriptor": descriptor, "registers": (next..end).collect::<Vec<_>>() }),
        );
        next = end;
        Ok(())
    };
    if !is_static {
        let owner = identity["class"]
            .as_str()
            .filter(|owner| owner.starts_with('L'))
            .ok_or("Invalid DEX receiver descriptor")?;
        add(owner, None)?;
    }
    for (index, descriptor) in prototype["parameters"]
        .as_array()
        .ok_or("DEX prototype unavailable")?
        .iter()
        .enumerate()
    {
        add(
            descriptor
                .as_str()
                .ok_or("Invalid DEX parameter descriptor")?,
            Some(index),
        )?;
    }
    if next != registers {
        return Err("DEX prototype does not match incoming registers");
    }
    let returns = prototype["return_type"]
        .as_str()
        .filter(|descriptor| *descriptor == "V" || type_width(descriptor).is_some())
        .ok_or("Invalid DEX return descriptor")?;
    Ok(
        json!({"static": is_static, "return_descriptor": returns, "slots": slots,
        "scope": "Declared types at method entry. Later register types are unverified."}),
    )
}

pub(super) fn render(
    instructions: &[Value],
    statements: &[(usize, String)],
    condition_index: usize,
    condition: &str,
) -> Option<Vec<String>> {
    let target = |index: usize| {
        let offset = instructions[index]["target_code_units"].as_u64()? as usize;
        statements
            .binary_search_by_key(&offset, |(offset, _)| *offset)
            .ok()
    };
    let taken = target(condition_index)?;
    let fallthrough = condition_index + 1;
    if taken <= fallthrough {
        return None;
    }

    let mut other_jumps = instructions.iter().enumerate().filter_map(|(index, row)| {
        (index != condition_index && row["target_code_units"].is_u64()).then_some(index)
    });
    let jump = other_jumps.next();
    if other_jumps.next().is_some() || jump.is_some_and(|index| index + 1 != taken) {
        return None;
    }

    let mut output = Vec::new();
    let emit = |output: &mut Vec<String>, range: std::ops::Range<usize>, indent: &str| {
        output.extend(
            statements[range]
                .iter()
                .map(|(_, statement)| format!("{indent}{statement}")),
        );
    };
    emit(&mut output, 0..condition_index, "");
    let continuation = match jump {
        None => {
            output.push(format!("if (!({condition})) {{"));
            emit(&mut output, fallthrough..taken, "    ");
            taken
        }
        Some(jump) => {
            let destination = target(jump)?;
            if destination == condition_index {
                output.push(format!("while (!({condition})) {{"));
                emit(&mut output, fallthrough..jump, "    ");
                taken
            } else if destination > taken {
                output.push(format!("if ({condition}) {{"));
                emit(&mut output, taken..destination, "    ");
                output.push("} else {".into());
                emit(&mut output, fallthrough..jump, "    ");
                destination
            } else {
                return None;
            }
        }
    };
    output.push("}".into());
    emit(&mut output, continuation..statements.len(), "");
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_receiver_wide_values_and_array_references_to_entry_registers() {
        let identity =
            json!({"class":"LNotes;","prototype":{"parameters":["J","[D","I"],"return_type":"V"}});
        let layout = parameter_layout(&identity, false, 8, 5).unwrap();
        assert_eq!(layout["slots"][0]["registers"], json!([3]));
        assert_eq!(layout["slots"][0]["receiver"], true);
        assert_eq!(layout["slots"][1]["registers"], json!([4, 5]));
        assert_eq!(layout["slots"][2]["registers"], json!([6]));
        assert_eq!(
            parameter_layout(&identity, true, 8, 4).unwrap()["slots"][0]["registers"],
            json!([4, 5])
        );
        assert!(parameter_layout(&identity, false, 8, 4).is_err());
    }
}

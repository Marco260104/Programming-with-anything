use super::u16_at;

pub(super) fn decode(
    bytes: &[u8],
    start: usize,
    pc: usize,
    count: usize,
    registers: u16,
    op: u8,
    a: u8,
    pending_result: &mut Option<u8>,
) -> Result<(usize, String, Option<String>), String> {
    Ok(match op {
        0x1c | 0x1f | 0x22 if pc + 1 < count => {
            if u16::from(a) >= registers {
                return Err("DEX type register out of bounds".into());
            }
            let index = u16_at(bytes, start + (pc + 1) * 2)?;
            let name = match op {
                0x1c => "const-class",
                0x1f => "check-cast",
                _ => "new-instance",
            };
            let expression = match op {
                0x1c => Some(format!("v{a} = dex::const_class(type@{index});")),
                0x1f => Some(format!("dex::check_cast(v{a}, type@{index});")),
                _ => Some(format!("v{a} = dex::new_instance(type@{index});")),
            };
            (2, format!("{name} v{a}, type@{index}"), expression)
        }
        0x20 | 0x23 if pc + 1 < count => {
            let left = a & 15;
            let right = a >> 4;
            if u16::from(left) >= registers || u16::from(right) >= registers {
                return Err("DEX type register out of bounds".into());
            }
            let index = u16_at(bytes, start + (pc + 1) * 2)?;
            let name = if op == 0x20 {
                "instance-of"
            } else {
                "new-array"
            };
            let expression = if op == 0x20 {
                Some(format!(
                    "v{left} = dex::instance_of(v{right}, type@{index});"
                ))
            } else {
                Some(format!("v{left} = dex::new_array(type@{index}, v{right});"))
            };
            (
                2,
                format!("{name} v{left}, v{right}, type@{index}"),
                expression,
            )
        }
        0x24 if pc + 2 < count => {
            let count = usize::from(a >> 4);
            if count > 5 {
                return Err("Invalid DEX array argument count".into());
            }
            let index = u16_at(bytes, start + (pc + 1) * 2)?;
            let packed = u16_at(bytes, start + (pc + 2) * 2)?;
            let args = [
                (packed & 15) as u8,
                ((packed >> 4) & 15) as u8,
                ((packed >> 8) & 15) as u8,
                ((packed >> 12) & 15) as u8,
                a & 15,
            ];
            if args[..count].iter().any(|&r| u16::from(r) >= registers) {
                return Err("DEX array register out of bounds".into());
            }
            let operands = args[..count]
                .iter()
                .map(|r| format!("v{r}"))
                .collect::<Vec<_>>()
                .join(", ");
            *pending_result = Some(0x0c);
            (
                3,
                format!("filled-new-array {{{operands}}}, type@{index}"),
                Some(format!(
                    "result = dex::filled_new_array(type@{index}, [{operands}]);"
                )),
            )
        }
        0x25 if pc + 2 < count => {
            let index = u16_at(bytes, start + (pc + 1) * 2)?;
            let first = u16_at(bytes, start + (pc + 2) * 2)?;
            if u32::from(first) + u32::from(a) > u32::from(registers) {
                return Err("DEX array range out of bounds".into());
            }
            *pending_result = Some(0x0c);
            let operands = (u32::from(first)..u32::from(first) + u32::from(a))
                .map(|r| format!("v{r}"))
                .collect::<Vec<_>>()
                .join(", ");
            (
                3,
                format!("filled-new-array/range first=v{first}, count={a}, type@{index}"),
                Some(format!(
                    "result = dex::filled_new_array(type@{index}, [{operands}]);"
                )),
            )
        }
        _ => return Err("Truncated DEX type or allocation instruction".into()),
    })
}

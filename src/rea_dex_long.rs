use super::u16_at;

pub(super) fn decode(
    bytes: &[u8],
    start: usize,
    pc: usize,
    count: usize,
    registers: u16,
    op: u8,
    a: u8,
) -> Result<(usize, String, Option<String>), String> {
    Ok(match op {
        0xa3..=0xa5 if pc + 1 < count => {
            let operands = u16_at(bytes, start + (pc + 1) * 2)?;
            let left = operands & 255;
            let distance = operands >> 8;
            let dest = u16::from(a);
            if dest + 1 >= registers || left + 1 >= registers || distance >= registers {
                return Err("DEX long shift register out of bounds".into());
            }
            let value = format!("wide(v{left}, v{})", left + 1);
            let (name, expression) = match op {
                0xa3 => (
                    "shl-long",
                    format!("i64::wrapping_shl({value}, (v{distance} as u32) & 63)"),
                ),
                0xa4 => (
                    "shr-long",
                    format!("({value} as i64) >> ((v{distance} as u32) & 63)"),
                ),
                _ => (
                    "ushr-long",
                    format!("(({value} as u64) >> ((v{distance} as u32) & 63)) as i64"),
                ),
            };
            (
                2,
                format!("{name} v{a}, v{left}, v{distance}"),
                Some(format!("wide(v{a}, v{}) = {expression};", dest + 1)),
            )
        }
        0xa0..=0xa2 if pc + 1 < count => {
            let operands = u16_at(bytes, start + (pc + 1) * 2)?;
            let left = operands & 255;
            let right = operands >> 8;
            let dest = u16::from(a);
            if [dest, left, right]
                .iter()
                .any(|r| u32::from(*r) + 1 >= u32::from(registers))
            {
                return Err("DEX long bitwise register pair out of bounds".into());
            }
            let (name, operator) = match op {
                0xa0 => ("and-long", "&"),
                0xa1 => ("or-long", "|"),
                _ => ("xor-long", "^"),
            };
            (
                2,
                format!("{name} v{a}, v{left}, v{right}"),
                Some(format!(
                    "wide(v{a}, v{}) = wide(v{left}, v{}) {operator} wide(v{right}, v{});",
                    dest + 1,
                    left + 1,
                    right + 1
                )),
            )
        }
        0x9b..=0x9f if pc + 1 < count => {
            let operands = u16_at(bytes, start + (pc + 1) * 2)?;
            let left = operands & 255;
            let right = operands >> 8;
            let dest = u16::from(a);
            if [dest, left, right]
                .iter()
                .any(|r| u32::from(*r) + 1 >= u32::from(registers))
            {
                return Err("DEX long arithmetic register pair out of bounds".into());
            }
            let (name, operation) = match op {
                0x9b => ("add-long", "wrapping_add"),
                0x9c => ("sub-long", "wrapping_sub"),
                0x9d => ("mul-long", "wrapping_mul"),
                0x9e => ("div-long", "div_long"),
                _ => ("rem-long", "rem_long"),
            };
            let namespace = if op >= 0x9e { "dex" } else { "i64" };
            (2, format!("{name} v{a}, v{left}, v{right}"),
                    Some(format!("wide(v{a}, v{}) = {namespace}::{operation}(wide(v{left}, v{}), wide(v{right}, v{}));",
                        dest + 1, left + 1, right + 1)))
        }
        0xbb..=0xc5 => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let shift = op >= 0xc3;
            if dest + 1 >= registers || source >= registers || (!shift && source + 1 >= registers) {
                return Err("DEX long two-address register out of bounds".into());
            }
            let names = [
                "add-long",
                "sub-long",
                "mul-long",
                "div-long",
                "rem-long",
                "and-long",
                "or-long",
                "xor-long",
                "shl-long",
                "shr-long",
                "ushr-long",
            ];
            let name = names[usize::from(op - 0xbb)];
            let left = format!("wide(v{dest}, v{})", dest + 1);
            let right = format!("wide(v{source}, v{})", source + 1);
            let expression = match op {
                0xbb => format!("i64::wrapping_add({left}, {right})"),
                0xbc => format!("i64::wrapping_sub({left}, {right})"),
                0xbd => format!("i64::wrapping_mul({left}, {right})"),
                0xbe => format!("dex::div_long({left}, {right})"),
                0xbf => format!("dex::rem_long({left}, {right})"),
                0xc0 => format!("{left} & {right}"),
                0xc1 => format!("{left} | {right}"),
                0xc2 => format!("{left} ^ {right}"),
                0xc3 => format!("i64::wrapping_shl({left}, (v{source} as u32) & 63)"),
                0xc4 => format!("({left} as i64) >> ((v{source} as u32) & 63)"),
                _ => format!("(({left} as u64) >> ((v{source} as u32) & 63)) as i64"),
            };
            (
                1,
                format!("{name}/2addr v{dest}, v{source}"),
                Some(format!("{left} = {expression};")),
            )
        }
        _ => return Err("Truncated or unsupported DEX long operation".into()),
    })
}

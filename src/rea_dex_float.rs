pub(super) fn decode(
    registers: u16,
    op: u8,
    a: u8,
) -> Result<(usize, String, Option<String>), String> {
    Ok(match op {
        0x7f | 0x80 => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let double = op == 0x80;
            if dest >= registers
                || source >= registers
                || (double && (dest + 1 >= registers || source + 1 >= registers))
            {
                return Err("DEX floating negation register out of bounds".into());
            }
            let (name, expression) = if double {
                (
                    "neg-double",
                    format!(
                        "wide(v{dest}, v{}) = (wide(v{source}, v{}) as u64) ^ 0x8000000000000000;",
                        dest + 1,
                        source + 1
                    ),
                )
            } else {
                (
                    "neg-float",
                    format!("v{dest} = (v{source} as u32) ^ 0x80000000;"),
                )
            };
            (1, format!("{name} v{dest}, v{source}"), Some(expression))
        }
        0x87 | 0x88 | 0x8a | 0x8b => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let double = op >= 0x8a;
            let long = matches!(op, 0x88 | 0x8b);
            if dest >= registers
                || source >= registers
                || (double && source + 1 >= registers)
                || (long && dest + 1 >= registers)
            {
                return Err("DEX floating to integer conversion register out of bounds".into());
            }
            let value = if double {
                format!("f64::from_bits(wide(v{source}, v{}) as u64)", source + 1)
            } else {
                format!("f32::from_bits(v{source} as u32)")
            };
            let name = match op {
                0x87 => "float-to-int",
                0x88 => "float-to-long",
                0x8a => "double-to-int",
                _ => "double-to-long",
            };
            let expression = if long {
                format!("wide(v{dest}, v{}) = ({value}) as i64;", dest + 1)
            } else {
                format!("v{dest} = ({value}) as i32;")
            };
            (1, format!("{name} v{dest}, v{source}"), Some(expression))
        }
        0x89 | 0x8c => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let widening = op == 0x89;
            if dest >= registers
                || source >= registers
                || (widening && dest + 1 >= registers)
                || (!widening && source + 1 >= registers)
            {
                return Err("DEX float precision conversion register out of bounds".into());
            }
            let (name, expression) = if widening {
                (
                    "float-to-double",
                    format!(
                        "wide(v{dest}, v{}) = (f32::from_bits(v{source} as u32) as f64).to_bits();",
                        dest + 1
                    ),
                )
            } else {
                (
                    "double-to-float",
                    format!(
                        "v{dest} = (f64::from_bits(wide(v{source}, v{}) as u64) as f32).to_bits();",
                        source + 1
                    ),
                )
            };
            (1, format!("{name} v{dest}, v{source}"), Some(expression))
        }
        0x85 | 0x86 => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let double = op == 0x86;
            if dest >= registers || source + 1 >= registers || (double && dest + 1 >= registers) {
                return Err("DEX long to float conversion register out of bounds".into());
            }
            let value = format!("wide(v{source}, v{}) as i64", source + 1);
            let (name, expression) = if double {
                (
                    "long-to-double",
                    format!(
                        "wide(v{dest}, v{}) = (({value}) as f64).to_bits();",
                        dest + 1
                    ),
                )
            } else {
                (
                    "long-to-float",
                    format!("v{dest} = (({value}) as f32).to_bits();"),
                )
            };
            (1, format!("{name} v{dest}, v{source}"), Some(expression))
        }
        0x82 | 0x83 => {
            let dest = u16::from(a & 15);
            let source = u16::from(a >> 4);
            let double = op == 0x83;
            if dest >= registers || source >= registers || (double && dest + 1 >= registers) {
                return Err("DEX integer to float conversion register out of bounds".into());
            }
            let (name, expression) = if double {
                (
                    "int-to-double",
                    format!(
                        "wide(v{dest}, v{}) = ((v{source} as i32) as f64).to_bits();",
                        dest + 1
                    ),
                )
            } else {
                (
                    "int-to-float",
                    format!("v{dest} = ((v{source} as i32) as f32).to_bits();"),
                )
            };
            (1, format!("{name} v{dest}, v{source}"), Some(expression))
        }
        _ => return Err("Unsupported DEX floating conversion".into()),
    })
}

pub(super) fn arithmetic(
    registers: u16,
    op: u8,
    a: u8,
    operands: u16,
) -> Result<(usize, String, Option<String>), String> {
    let two = op >= 0xc6;
    let kind = if two { op - 0xc6 } else { op - 0xa6 };
    let double = kind >= 5;
    let (dest, left, right, width) = if two {
        (u16::from(a & 15), u16::from(a & 15), u16::from(a >> 4), 1)
    } else {
        (u16::from(a), operands & 255, operands >> 8, 2)
    };
    if [dest, left, right]
        .iter()
        .any(|r| *r >= registers || (double && u32::from(*r) + 1 >= u32::from(registers)))
    {
        return Err("DEX floating arithmetic register out of bounds".into());
    }
    let value = |r: u16| {
        if double {
            format!("f64::from_bits(wide(v{r}, v{}) as u64)", r + 1)
        } else {
            format!("f32::from_bits(v{r} as u32)")
        }
    };
    let operation = usize::from(kind % 5);
    let operator = ["+", "-", "*", "/", "%"][operation];
    let name = ["add", "sub", "mul", "div", "rem"][operation];
    let ty = if double { "double" } else { "float" };
    let suffix = if two { "/2addr" } else { "" };
    let instruction = if two {
        format!("{name}-{ty}{suffix} v{dest}, v{right}")
    } else {
        format!("{name}-{ty} v{dest}, v{left}, v{right}")
    };
    let result = if double {
        format!("wide(v{dest}, v{})", dest + 1)
    } else {
        format!("v{dest}")
    };
    Ok((
        width,
        instruction,
        Some(format!(
            "{result} = ({} {operator} {}).to_bits();",
            value(left),
            value(right)
        )),
    ))
}

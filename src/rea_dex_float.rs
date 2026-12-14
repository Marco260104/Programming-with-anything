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

use yaxpeax_arm::armv8::a64::{Instruction, Opcode, Operand, ShiftStyle, SizeCode};

pub(super) fn statement(ins: &Instruction, word: u32) -> Option<String> {
    match word {
        0xd65f03c0 => return Some("return;".into()),
        0xd503201f => return Some("nop;".into()),
        _ => {}
    }
    let (size, dst) = match ins.operands[0] {
        Operand::Register(size, n) | Operand::RegisterOrSP(size, n) if n < 30 => (size, n),
        _ => return None,
    };
    let width = if size == SizeCode::W { 32 } else { 64 };
    let mask = if width == 32 {
        u32::MAX as u64
    } else {
        u64::MAX
    };
    let read = |n| match n {
        31 => "0".to_string(),
        _ if width == 32 => format!("low32(x{n})"),
        _ => format!("x{n}"),
    };
    let register = |index: usize| match ins.operands[index] {
        Operand::Register(s, n) if s == size => Some(read(n)),
        _ => None,
    };
    let expr = match ins.opcode {
        Opcode::MADD | Opcode::MSUB => {
            let left = register(1)?;
            let right = register(2)?;
            let accumulator = register(3)?;
            let product = format!("mul{width}({left}, {right})");
            match ins.opcode {
                Opcode::MSUB => format!("sub{width}({accumulator}, {product})"),
                _ if accumulator == "0" => product,
                _ => format!("add{width}({accumulator}, {product})"),
            }
        }
        Opcode::UDIV | Opcode::SDIV => {
            let left = register(1)?;
            let right = register(2)?;
            let operation = if ins.opcode == Opcode::SDIV { "sdiv" } else { "udiv" };
            format!("arm64::{operation}{width}({left}, {right})")
        }
        Opcode::MOVZ | Opcode::MOVN | Opcode::MOVK => {
            let Operand::ImmShift(value, shift) = ins.operands[1] else {
                return None;
            };
            if shift >= width {
                return None;
            }
            let bits = u64::from(value) << shift;
            match ins.opcode {
                Opcode::MOVN => format!("{:#x}", !bits & mask),
                Opcode::MOVK => {
                    let keep = !(0xffffu64 << shift) & mask;
                    format!("({} & {keep:#x}) | {bits:#x}", read(dst))
                }
                _ => format!("{bits:#x}"),
            }
        }
        Opcode::ADD | Opcode::SUB | Opcode::AND | Opcode::ORR | Opcode::EOR => {
            let left = match ins.operands[1] {
                Operand::Register(s, n) if s == size => read(n),
                Operand::RegisterOrSP(s, n) if s == size && n < 31 => read(n),
                _ => return None,
            };
            let right = match ins.operands[2] {
                Operand::ImmShift(v, shift) if shift < width => {
                    format!("{:#x}", u64::from(v) << shift)
                }
                Operand::Immediate(v) => format!("{v:#x}"),
                Operand::Imm64(v) => format!("{v:#x}"),
                Operand::RegShift(style, shift, s, n) if s == size && shift < width => {
                    let op = match style {
                        ShiftStyle::LSL => "shl",
                        ShiftStyle::LSR => "shr",
                        ShiftStyle::ASR => "sar",
                        ShiftStyle::ROR => "ror",
                        _ => return None,
                    };
                    if shift == 0 {
                        read(n)
                    } else {
                        format!("{op}{width}({}, {shift})", read(n))
                    }
                }
                _ => return None,
            };
            match ins.opcode {
                Opcode::ADD => format!("add{width}({left}, {right})"),
                Opcode::SUB => format!("sub{width}({left}, {right})"),
                Opcode::AND => format!("{left} & {right}"),
                Opcode::ORR if left == "0" => right,
                Opcode::ORR => format!("{left} | {right}"),
                _ => format!("{left} ^ {right}"),
            }
        }
        _ => return None,
    };
    Some(if width == 32 {
        format!("x{dst} = zero_extend32({expr});")
    } else {
        format!("x{dst} = {expr};")
    })
}

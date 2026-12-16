use iced_x86::{Code, Instruction, Mnemonic, OpKind, Register};

fn register_name(reg: Register) -> String {
    format!("{reg:?}").to_ascii_lowercase()
}

fn read(reg: Register, bits: u32) -> String {
    if bits == 64 && reg.is_gpr32() {
        format!("low32({})", register_name(reg.full_register()))
    } else {
        register_name(reg)
    }
}

pub(super) fn statement(ins: &Instruction, bits: u32) -> Option<String> {
    if ins.has_lock_prefix() || ins.has_rep_prefix() || ins.has_repne_prefix() {
        return None;
    }
    match (bits, ins.code()) {
        (64, Code::Retnq) | (32, Code::Retnd) => return Some("return;".into()),
        _ => {}
    }
    if ins.mnemonic() == Mnemonic::Nop {
        return Some("nop;".into());
    }
    let dst = ins.op0_register();
    if !(dst.is_gpr32() || (bits == 64 && dst.is_gpr64()))
        || matches!(dst, Register::ESP | Register::RSP)
    {
        return None;
    }
    let width = if dst.is_gpr32() { 32 } else { 64 };
    let left = read(dst, bits);
    let expr = match ins.op_count() {
        1 => match ins.mnemonic() {
            Mnemonic::Inc => format!("add{width}({left}, 1)"),
            Mnemonic::Dec => format!("sub{width}({left}, 1)"),
            Mnemonic::Neg => format!("sub{width}(0, {left})"),
            Mnemonic::Not => format!("not{width}({left})"),
            _ => return None,
        },
        2 => {
            let right = match ins.op1_kind() {
                OpKind::Register
                    if ins.op1_register().size() == dst.size() && ins.op1_register().is_gpr() =>
                {
                    read(ins.op1_register(), bits)
                }
                OpKind::Immediate32 | OpKind::Immediate8to32 => {
                    format!("{:#x}", ins.immediate(1) as u32)
                }
                OpKind::Immediate64 | OpKind::Immediate32to64 | OpKind::Immediate8to64 => {
                    format!("{:#x}", ins.immediate(1))
                }
                _ => return None,
            };
            match ins.mnemonic() {
                Mnemonic::Mov => right,
                Mnemonic::Xor | Mnemonic::Sub if left == right => "0".into(),
                Mnemonic::Add => format!("add{width}({left}, {right})"),
                Mnemonic::Sub => format!("sub{width}({left}, {right})"),
                Mnemonic::Imul => format!("mul{width}({left}, {right})"),
                Mnemonic::And => format!("{left} & {right}"),
                Mnemonic::Or => format!("{left} | {right}"),
                Mnemonic::Xor => format!("{left} ^ {right}"),
                _ => return None,
            }
        }
        _ => return None,
    };
    if bits == 64 && width == 32 {
        Some(format!(
            "{} = zero_extend32({expr});",
            register_name(dst.full_register())
        ))
    } else {
        Some(format!("{} = {expr};", register_name(dst)))
    }
}

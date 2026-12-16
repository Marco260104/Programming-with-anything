#[path = "rea_arm64_pseudo.rs"]
mod pseudo;

use serde_json::{json, Value};
use yaxpeax_arch::{Decoder, U8Reader};
use yaxpeax_arm::armv8::a64::{InstDecoder, Opcode, Operand};

pub fn disassemble(bytes: &[u8], address: u64) -> Value {
    let decoder = InstDecoder::default();
    let mut instructions = Vec::new();
    let mut statements = Some(Vec::new());
    let mut stop = "input_limit";
    if address % 4 != 0 { return json!({"architecture":"ARM64","instructions":[],"stop_reason":"unaligned_entry"}); }
    for (index, word) in bytes.chunks_exact(4).take(32).enumerate() {
        let Some(ip) = address.checked_add(index as u64 * 4) else { stop = "address_overflow"; break; };
        let mut reader = U8Reader::new(word);
        let instruction = match decoder.decode(&mut reader) { Ok(value) => value, Err(_) => { stop = "unsupported_or_invalid_instruction"; break; } };
        let mut item = json!({"address":ip,"size":4,"instruction":instruction.to_string()});
        if matches!(instruction.opcode, Opcode::B | Opcode::BL | Opcode::Bcc(_) | Opcode::CBZ | Opcode::CBNZ | Opcode::TBZ | Opcode::TBNZ) {
            if let Some(offset) = instruction.operands.iter().find_map(|op| if let Operand::PCOffset(value) = op { Some(*value) } else { None }) {
                if let Some(target) = ip.checked_add_signed(offset) { item["direct_target"] = json!(target); }
            }
        }
        let boundary = matches!(instruction.opcode, Opcode::B | Opcode::BR | Opcode::RET | Opcode::ERET | Opcode::DRPS | Opcode::BRK | Opcode::HLT | Opcode::SVC | Opcode::HVC | Opcode::SMC);
        statements = statements.and_then(|mut lines| {
            lines.push(pseudo::statement(&instruction, u32::from_le_bytes(word.try_into().ok()?))?);
            Some(lines)
        });
        instructions.push(item);
        if boundary { stop = "control_flow_boundary"; break; }
    }
    if instructions.len() == 32 && stop == "input_limit" { stop = "instruction_limit"; }
    let mut report = json!({"architecture":"ARM64","start_address":address,"instructions":instructions,"stop_reason":stop,
        "limitations":"Linear static decode from the entry point only; branch targets are not followed, and bytes may not be executable instructions. No source code is recovered."});
    if let Some(lines) = statements.filter(|lines| lines.len() > 1 && lines.last().is_some_and(|s| s == "return;")) {
        report["register_pseudocode"] = json!(lines);
        report["pseudocode_scope"] = json!("ARM64 register effects only. Arithmetic wraps to operand width. Division by zero yields zero; signed division truncates toward zero and MIN / -1 yields MIN. No calling convention inferred.");
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translates_arm64_registers_and_rejects_unsupported_blocks() {
        let decode = |words: &[u32]| {
            let bytes = words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
            disassemble(&bytes, 0x1000)
        };
        let result = decode(&[0xd2800540, 0x91000401, 0x0b010400, 0xd65f03c0]);
        assert_eq!(result["register_pseudocode"], json!(["x0 = 0x2a;", "x1 = add64(x0, 0x1);",
            "x0 = zero_extend32(add32(low32(x0), shl32(low32(x1), 1)));", "return;"]), "{result}");
        let constants = decode(&[0x12800000, 0x72a00020, 0xaa0003e1, 0xd65f03c0]);
        assert_eq!(constants["register_pseudocode"], json!(["x0 = zero_extend32(0xffffffff);",
            "x0 = zero_extend32((low32(x0) & 0xffff) | 0x10000);", "x1 = x0;", "return;"]), "{constants}");
        for word in [0x910003e0, 0x9100001f, 0x94000001, 0xf9400000, 0xd280001e] {
            assert!(decode(&[word, 0xd65f03c0])["register_pseudocode"].is_null());
        }
        assert!(decode(&[0xd2800540])["register_pseudocode"].is_null());
    }

    #[test]
    fn renders_width_specific_multiply_and_divide() {
        let words = [0x9b020c20u32, 0x1b069ca4, 0x9ac20c20, 0x1ac50883, 0xd65f03c0];
        let bytes = words.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let result = disassemble(&bytes, 0);
        assert_eq!(result["register_pseudocode"], json!([
            "x0 = add64(x3, mul64(x1, x2));",
            "x4 = zero_extend32(sub32(low32(x7), mul32(low32(x5), low32(x6))));",
            "x0 = arm64::sdiv64(x1, x2);",
            "x3 = zero_extend32(arm64::udiv32(low32(x4), low32(x5)));",
            "return;"
        ]), "{result}");
    }

    #[test]
    fn decodes_arm64_direct_call_and_return() {
        let data = [0x1f,0x20,0x03,0xd5, 0x02,0x00,0x00,0x94, 0xc0,0x03,0x5f,0xd6];
        let result = disassemble(&data, 0x1000);
        assert_eq!(result["instructions"][1]["direct_target"], 0x100cu64);
        assert_eq!(result["stop_reason"], "control_flow_boundary");
        assert_eq!(result["instructions"].as_array().unwrap().len(), 3);
        assert_eq!(disassemble(&data, 1)["stop_reason"], "unaligned_entry");
    }
}

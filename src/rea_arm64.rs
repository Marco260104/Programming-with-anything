use serde_json::{json, Value};
use yaxpeax_arch::{Decoder, U8Reader};
use yaxpeax_arm::armv8::a64::{InstDecoder, Opcode, Operand};

pub fn disassemble(bytes: &[u8], address: u64) -> Value {
    let decoder = InstDecoder::default();
    let mut instructions = Vec::new();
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
        instructions.push(item);
        if boundary { stop = "control_flow_boundary"; break; }
    }
    if instructions.len() == 32 && stop == "input_limit" { stop = "instruction_limit"; }
    json!({"architecture":"ARM64","start_address":address,"instructions":instructions,"stop_reason":stop,
        "limitations":"Linear static decode from the entry point only; branch targets are not followed, and bytes may not be executable instructions. No source code is recovered."})
}

#[cfg(test)]
mod tests {
    use super::*;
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

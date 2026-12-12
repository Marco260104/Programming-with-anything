use iced_x86::{Decoder, DecoderOptions, FlowControl, Formatter, IntelFormatter, OpKind, Register};
use serde_json::{json, Value};

pub fn disassemble(bytes: &[u8], bits: u32, address: u64) -> Value {
    let mut decoder = Decoder::with_ip(bits, bytes, address, DecoderOptions::NONE);
    let mut formatter = IntelFormatter::new();
    let mut instructions = Vec::new();
    let mut stop = "input_limit";
    while decoder.can_decode() && instructions.len() < 32 {
        let instruction = decoder.decode();
        if instruction.is_invalid() { stop = "invalid_or_incomplete_instruction"; break; }
        let mut text = String::new();
        formatter.format(&instruction, &mut text);
        let mut item = json!({"address":instruction.ip(),"size":instruction.len(),"instruction":text});
        let flow = instruction.flow_control();
        if matches!(flow, FlowControl::Call | FlowControl::ConditionalBranch | FlowControl::UnconditionalBranch)
            && matches!(instruction.op0_kind(), OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64) {
            item["direct_target"] = json!(instruction.near_branch_target());
        }
        if matches!(flow, FlowControl::IndirectCall | FlowControl::IndirectBranch)
            && instruction.op0_kind() == OpKind::Memory && instruction.segment_prefix() == Register::None {
            if instruction.is_ip_rel_memory_operand() {
                item["indirect_memory_address"] = json!(instruction.ip_rel_memory_address());
            } else if bits == 32 && instruction.memory_base() == Register::None && instruction.memory_index() == Register::None {
                item["indirect_memory_address"] = json!(instruction.memory_displacement64());
            }
        }
        instructions.push(item);
        if matches!(flow, FlowControl::Return | FlowControl::UnconditionalBranch | FlowControl::IndirectBranch | FlowControl::Exception | FlowControl::Interrupt) {
            stop = "control_flow_boundary"; break;
        }
    }
    if instructions.len() == 32 && stop == "input_limit" { stop = "instruction_limit"; }
    json!({"architecture":if bits == 64 {"x86_64"} else {"x86"},"start_address":address,"instructions":instructions,"stop_reason":stop,
        "limitations":"Linear static decode from the entry point only; branch targets are not followed, and bytes may not be executable instructions. No source code is recovered."})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_calls_and_stops_at_return() {
        let data = [0x55,0x48,0x89,0xe5,0xe8,0x02,0,0,0,0xc3,0xcc];
        let out = disassemble(&data, 64, 0x1000);
        assert_eq!(out["instructions"][0]["instruction"], "push rbp");
        assert_eq!(out["instructions"][2]["direct_target"], 0x100bu64);
        assert_eq!(out["stop_reason"], "control_flow_boundary");
        assert_eq!(out["instructions"].as_array().unwrap().len(), 4);
        assert_eq!(disassemble(&[0x0f], 64, 0)["stop_reason"], "invalid_or_incomplete_instruction");
        let indirect = disassemble(&[0xff,0x15,0x12,0,0,0,0xc3], 64, 0x1000);
        assert_eq!(indirect["instructions"][0]["indirect_memory_address"], 0x1018);
        let segmented = disassemble(&[0x64,0xff,0x15,0x12,0,0,0], 64, 0x1000);
        assert!(segmented["instructions"][0]["indirect_memory_address"].is_null());
        let absolute = disassemble(&[0xff,0x15,0x80,0x10,0x40,0], 32, 0x401000);
        assert_eq!(absolute["instructions"][0]["indirect_memory_address"], 0x401080);
    }
}

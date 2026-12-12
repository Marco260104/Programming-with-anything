use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};

pub fn inspect(bytes: &[u8], start: u64, decode: impl Fn(&[u8], u64) -> Value) -> Value {
    let mut root = decode(bytes, start);
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    let mut edges = Vec::new();
    let mut blocks = Vec::new();
    let mut external_count = 0usize;
    let mut edge_truncated = false;
    seen.insert(start);
    queue.push_back((start, root.clone()));
    while let Some((address, block)) = queue.pop_front() {
        if let Some(instructions) = block["instructions"].as_array() {
            for instruction in instructions {
                let Some(target) = instruction["direct_target"].as_u64() else { continue };
                let within = target.checked_sub(start).is_some_and(|offset| offset < bytes.len() as u64);
                if edges.len() < 256 {
                    edges.push(json!({"from":instruction["address"],"to":target,"within_window":within}));
                } else { edge_truncated = true; }
                if !within { external_count += 1; continue; }
                if seen.insert(target) {
                    if seen.len() <= 8 {
                        let offset = (target - start) as usize;
                        queue.push_back((target, decode(&bytes[offset..], target)));
                    }
                }
            }
        }
        if address != start { blocks.push(block); }
    }
    root["reference_trace"] = json!({"edges":edges,"candidate_blocks":blocks,"external_target_count":external_count,
        "truncated":seen.len()>8 || edge_truncated,"window_bytes":bytes.len(),
        "limitations":"Only direct targets within the inspected byte window are followed. Candidate blocks may overlap or represent data; indirect calls, dynamic dispatch and targets outside this window are not resolved."});
    root["limitations"] = json!("Static candidate instructions from the entry point and bounded direct references only; no source code is recovered. See reference_trace for coverage limits.");
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_local_calls_and_bounds_external_targets() {
        let bytes = [0xe8,0x03,0,0,0,0xc3,0x90,0x90,0xe8,0xf3,0xff,0xff,0xff,0xc3];
        let result = inspect(&bytes, 0x1000, |data, address| super::super::x86::disassemble(data,64,address));
        assert_eq!(result["reference_trace"]["edges"][0]["to"], 0x1008);
        assert_eq!(result["reference_trace"]["candidate_blocks"].as_array().unwrap().len(), 1);
        assert_eq!(result["reference_trace"]["edges"][1]["to"], 0x1000);
        let external = inspect(&[0xe9,0xff,0x7f,0,0], 0x2000, |data, address| super::super::x86::disassemble(data,64,address));
        assert_eq!(external["reference_trace"]["external_target_count"], 1);
        assert!(external["reference_trace"]["candidate_blocks"].as_array().unwrap().is_empty());
    }
    #[test]
    fn follows_aligned_arm64_calls() {
        let bytes = [0x02,0x00,0x00,0x94, 0xc0,0x03,0x5f,0xd6, 0xc0,0x03,0x5f,0xd6];
        let result = inspect(&bytes, 0x1000, super::super::arm64::disassemble);
        assert_eq!(result["reference_trace"]["edges"][0]["to"], 0x1008);
        assert_eq!(result["reference_trace"]["candidate_blocks"].as_array().unwrap().len(), 1);
    }
}

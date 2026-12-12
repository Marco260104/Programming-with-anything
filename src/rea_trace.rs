use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};

pub fn inspect(bytes: &[u8], start: u64, decode: impl Fn(&[u8], u64) -> Value, mut read_target: impl FnMut(u64) -> Result<Vec<u8>, String>) -> Value {
    let mut root = decode(bytes, start);
    let mut queue = VecDeque::new();
    let mut seen = HashSet::new();
    let mut edges = Vec::new();
    let mut blocks = Vec::new();
    let mut external_count = 0usize;
    let mut edge_truncated = false;
    let mut unresolved = Vec::new();
    let mut limit_reached = false;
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
                if seen.insert(target) {
                    if seen.len() <= 8 {
                        match read_target(target) {
                            Ok(data) if !data.is_empty() && data.len() <= 256 => queue.push_back((target, decode(&data, target))),
                            Ok(_) => { external_count += 1; unresolved.push(json!({"address":target,"reason":"Empty or oversized target"})); }
                            Err(error) => { external_count += 1; unresolved.push(json!({"address":target,"reason":error})); }
                        }
                    } else { limit_reached = true; }
                }
            }
        }
        if address != start { blocks.push(block); }
    }
    root["reference_trace"] = json!({"edges":edges,"candidate_blocks":blocks,"unresolved_target_count":external_count,
        "unresolved_targets":unresolved,"truncated":limit_reached || edge_truncated,"window_bytes":bytes.len(),
        "limitations":"At most eight candidate blocks of 256 bytes are read from mapped executable regions. Blocks may overlap or represent data; indirect calls and dynamic dispatch are not resolved."});
    root["limitations"] = json!("Static candidate instructions from the entry point and bounded direct references only; no source code is recovered. See reference_trace for coverage limits.");
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_local_calls_and_bounds_external_targets() {
        let bytes = [0xe8,0x03,0,0,0,0xc3,0x90,0x90,0xe8,0xf3,0xff,0xff,0xff,0xc3];
        let result = inspect(&bytes, 0x1000, |data, address| super::super::x86::disassemble(data,64,address), |address| address.checked_sub(0x1000).and_then(|o| bytes.get(o as usize..)).map(|b| b.to_vec()).ok_or("outside".into()));
        assert_eq!(result["reference_trace"]["edges"][0]["to"], 0x1008);
        assert_eq!(result["reference_trace"]["candidate_blocks"].as_array().unwrap().len(), 1);
        assert_eq!(result["reference_trace"]["edges"][1]["to"], 0x1000);
        let external = inspect(&[0xe9,0xff,0x7f,0,0], 0x2000, |data, address| super::super::x86::disassemble(data,64,address), |_| Err("outside".into()));
        assert_eq!(external["reference_trace"]["unresolved_target_count"], 1);
        assert!(external["reference_trace"]["candidate_blocks"].as_array().unwrap().is_empty());
    }
    #[test]
    fn follows_aligned_arm64_calls() {
        let bytes = [0x02,0x00,0x00,0x94, 0xc0,0x03,0x5f,0xd6, 0xc0,0x03,0x5f,0xd6];
        let result = inspect(&bytes, 0x1000, super::super::arm64::disassemble, |address| address.checked_sub(0x1000).and_then(|o| bytes.get(o as usize..)).map(|b| b.to_vec()).ok_or("outside".into()));
        assert_eq!(result["reference_trace"]["edges"][0]["to"], 0x1008);
        assert_eq!(result["reference_trace"]["candidate_blocks"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn caps_reads_of_distinct_targets() {
        let mut reads = 0;
        let result = inspect(&[1], 0, |_, address| {
            if address == 0 { json!({"instructions":(1..20).map(|i| json!({"address":0,"direct_target":i})).collect::<Vec<_>>()}) }
            else { json!({"start_address":address,"instructions":[]}) }
        }, |_| { reads += 1; Ok(vec![1]) });
        assert_eq!(reads, 7);
        assert_eq!(result["reference_trace"]["candidate_blocks"].as_array().unwrap().len(), 7);
        assert_eq!(result["reference_trace"]["truncated"], true);
    }
}

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

fn read(file: &mut (impl Read + Seek), size: u64, offset: u64, data: &mut [u8]) -> Result<(), String> {
    if offset.checked_add(data.len() as u64).is_none_or(|end| end > size) { return Err("ELF data exceeds file bounds".into()); }
    file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    file.read_exact(data).map_err(|e| e.to_string())
}
fn u16at(b: &[u8], n: usize, le: bool) -> u16 { let x = b[n..n+2].try_into().unwrap(); if le { u16::from_le_bytes(x) } else { u16::from_be_bytes(x) } }
fn u32at(b: &[u8], n: usize, le: bool) -> u32 { let x = b[n..n+4].try_into().unwrap(); if le { u32::from_le_bytes(x) } else { u32::from_be_bytes(x) } }
fn u64at(b: &[u8], n: usize, le: bool) -> u64 { let x = b[n..n+8].try_into().unwrap(); if le { u64::from_le_bytes(x) } else { u64::from_be_bytes(x) } }

struct Segment { kind: u32, offset: u64, address: u64, file_size: u64, executable: bool }

fn dependencies(file: &mut (impl Read + Seek), size: u64, segments: &[Segment], wide: bool, le: bool) -> Result<Value, String> {
    let dynamic: Vec<_> = segments.iter().filter(|s| s.kind == 2).collect();
    if dynamic.is_empty() { return Ok(json!({"libraries":[],"dynamic_segment_present":false,"truncated":false})); }
    if dynamic.len() != 1 { return Err("Multiple ELF dynamic segments".into()); }
    let segment = dynamic[0];
    let width = if wide { 16u64 } else { 8 };
    if segment.offset.checked_add(segment.file_size).is_none_or(|end| end > size) { return Err("ELF dynamic segment exceeds file bounds".into()); }
    let mut string_address = None;
    let mut string_size = None;
    let mut names = Vec::new();
    let mut terminated = false;
    for i in 0..(segment.file_size / width).min(4096) {
        let mut b = [0u8; 16];
        read(file, size, segment.offset + i * width, &mut b[..width as usize])?;
        let tag = if wide { u64at(&b,0,le) } else { u64::from(u32at(&b,0,le)) };
        let val = if wide { u64at(&b,8,le) } else { u64::from(u32at(&b,4,le)) };
        match tag { 0 => { terminated = true; break; }, 1 => names.push(val), 5 => string_address = Some(val), 10 => string_size = Some(val), _ => {} }
    }
    if !terminated { return Err("ELF dynamic entries missing terminator or exceed limit".into()); }
    if names.is_empty() { return Ok(json!({"libraries":[],"dynamic_segment_present":true,"truncated":false})); }
    let address = string_address.ok_or("Missing ELF dynamic string table")?;
    let length = string_size.ok_or("Missing ELF dynamic string table size")?;
    let mut table_offset = None;
    for seg in segments.iter().filter(|s| s.kind == 1) {
        if address < seg.address { continue; }
        let delta = address - seg.address;
        if delta.checked_add(length).is_none_or(|end| end > seg.file_size) { continue; }
        let offset = seg.offset.checked_add(delta).ok_or("ELF string table offset overflow")?;
        if offset.checked_add(length).is_none_or(|end| end > size) { continue; }
        if table_offset.replace(offset).is_some() { return Err("Ambiguous ELF string table mapping".into()); }
    }
    let table_offset = table_offset.ok_or("ELF string table is not file-backed")?;
    let truncated = names.len() > 128;
    let mut libraries = Vec::new();
    for index in names.into_iter().take(128) {
        if index >= length { return Err("ELF library name offset out of bounds".into()); }
        let mut name = vec![0u8; (length - index).min(512) as usize];
        read(file, size, table_offset + index, &mut name)?;
        let end = name.iter().position(|&b| b == 0).ok_or("Unterminated or oversized ELF library name")?;
        libraries.push(std::str::from_utf8(&name[..end]).map_err(|_| "Invalid ELF library name")?.to_owned());
    }
    Ok(json!({"libraries":libraries,"dynamic_segment_present":true,"truncated":truncated,"limitations":"DT_NEEDED entries only; dynamically loaded libraries are not shown."}))
}

pub fn inspect(file: &mut (impl Read + Seek), size: u64) -> Result<Value, String> {
    let mut header = [0u8; 64];
    read(file, size, 0, &mut header[..16])?;
    if &header[..4] != b"\x7fELF" { return Err("Invalid ELF signature".into()); }
    let wide = match header[4] { 1=>false,2=>true,_=>return Err("Unsupported ELF class".into()) };
    let le = match header[5] { 1=>true,2=>false,_=>return Err("Unsupported ELF byte order".into()) };
    let header_len = if wide { 64 } else { 52 };
    read(file, size, 0, &mut header[..header_len])?;
    let (entry, phoff, entsize, count) = if wide { (u64at(&header,24,le),u64at(&header,32,le),u16at(&header,54,le),u16at(&header,56,le)) }
        else { (u64::from(u32at(&header,24,le)),u64::from(u32at(&header,28,le)),u16at(&header,42,le),u16at(&header,44,le)) };
    let minsize = if wide { 56 } else { 32 };
    if count == 0xffff { return Err("Extended ELF program header count is not supported".into()); }
    if count > 0 && (entsize < minsize || phoff.checked_add(u64::from(entsize) * u64::from(count)).is_none_or(|end| end > size)) { return Err("Invalid ELF program header table".into()); }
    let mut segments = Vec::new();
    let mut output = Vec::new();
    for index in 0..count.min(128) {
        let mut b = [0u8; 56];
        read(file, size, phoff + u64::from(index) * u64::from(entsize), &mut b[..minsize as usize])?;
        let kind = u32at(&b,0,le);
        let (flags, offset, address, file_size, memory_size) = if wide { (u32at(&b,4,le),u64at(&b,8,le),u64at(&b,16,le),u64at(&b,32,le),u64at(&b,40,le)) }
            else { (u32at(&b,24,le),u64::from(u32at(&b,4,le)),u64::from(u32at(&b,8,le)),u64::from(u32at(&b,16,le)),u64::from(u32at(&b,20,le))) };
        output.push(json!({"index":index,"type":kind,"file_offset":offset,"file_size":file_size,"virtual_address":address,"memory_size":memory_size,
            "file_range_valid":offset.checked_add(file_size).is_some_and(|v| v <= size),"readable":flags & 4 != 0,"writable":flags & 2 != 0,"executable":flags & 1 != 0}));
        segments.push(Segment {kind,offset,address,file_size,executable: flags & 1 != 0});
    }
    let mut result = json!({"entry_point":entry,"program_header_count":count,"segments":output,"truncated":count>128,
        "limitations":"Static program headers, bounded dependencies and entry-point instructions where supported; symbols and relocations are not analyzed."});
    if count > 128 { result["dependencies_error"] = json!("Program header limit prevents reliable dependency mapping"); }
    else { match dependencies(file,size,&segments,wide,le) { Ok(value)=>result["dependencies"]=value, Err(error)=>result["dependencies_error"]=json!(error) } }
    let machine = u16at(&header,18,le);
    if count <= 128 && entry != 0 && le && matches!((machine,wide), (3,false) | (62,true) | (183,true)) {
        let decode = (|| -> Result<Value, String> {
            let mut selected = None;
            for segment in segments.iter().filter(|s| s.kind == 1) {
                if entry < segment.address { continue; }
                let delta = entry - segment.address;
                if delta >= segment.file_size { continue; }
                let offset = segment.offset.checked_add(delta).ok_or("ELF entry offset overflow")?;
                if offset >= size { continue; }
                if selected.replace((segment, delta, offset)).is_some() { return Err("Ambiguous ELF entry mapping".into()); }
            }
            let (segment, delta, offset) = selected.ok_or("ELF entry point is not file-backed")?;
            if !segment.executable { return Err("ELF entry segment is not executable".into()); }
            let available = (segment.file_size - delta).min(size - offset).min(256);
            let mut bytes = vec![0u8; available as usize];
            read(file,size,offset,&mut bytes)?;
            Ok(super::trace::inspect(&bytes, entry, |data, address| if machine == 183 { super::arm64::disassemble(data, address) } else { super::x86::disassemble(data, if wide {64} else {32}, address) }, |target| {
                let mut selected = None;
                for segment in segments.iter().filter(|s| s.kind == 1) {
                    let Some(delta) = target.checked_sub(segment.address) else { continue };
                    if delta >= segment.file_size { continue; }
                    let offset = segment.offset.checked_add(delta).ok_or("ELF target offset overflow")?;
                    if offset >= size { continue; }
                    if selected.replace((segment,delta,offset)).is_some() { return Err("Ambiguous ELF target mapping".into()); }
                }
                let (segment,delta,offset) = selected.ok_or("ELF target is not file-backed")?;
                if !segment.executable { return Err("ELF target segment is not executable".into()); }
                let mut data = vec![0; (segment.file_size-delta).min(size-offset).min(256) as usize];
                read(file,size,offset,&mut data)?;
                Ok(data)
            }))
        })();
        match decode { Ok(value)=>result["entry_disassembly"]=value, Err(error)=>result["entry_disassembly_error"]=json!(error) }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_elf64_load_segments_and_dynamic_dependencies() {
        let mut bytes = vec![0u8; 512];
        bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
        bytes[18..20].copy_from_slice(&62u16.to_le_bytes());
        bytes[24..32].copy_from_slice(&0x1140u64.to_le_bytes());
        bytes[32..40].copy_from_slice(&64u64.to_le_bytes());
        bytes[54..56].copy_from_slice(&56u16.to_le_bytes());
        bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
        bytes[64..68].copy_from_slice(&1u32.to_le_bytes());
        bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[80..88].copy_from_slice(&0x1000u64.to_le_bytes());
        bytes[96..104].copy_from_slice(&512u64.to_le_bytes());
        bytes[104..112].copy_from_slice(&512u64.to_le_bytes());
        bytes[120..124].copy_from_slice(&2u32.to_le_bytes());
        bytes[128..136].copy_from_slice(&200u64.to_le_bytes());
        bytes[152..160].copy_from_slice(&64u64.to_le_bytes());
        for (at, value) in [(200,1u64),(208,1),(216,5),(224,0x1120),(232,10),(240,32)] {
            bytes[at..at+8].copy_from_slice(&value.to_le_bytes());
        }
        bytes[288..300].copy_from_slice(b"\0libc.so.6\0\0");
        bytes[320..325].copy_from_slice(&[0x55,0x48,0x89,0xe5,0xc3]);
        let result = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(result["entry_point"], 0x1140);
        assert_eq!(result["segments"][0]["executable"], true);
        assert_eq!(result["dependencies"]["libraries"][0], "libc.so.6");
        assert_eq!(result["entry_disassembly"]["instructions"][0]["instruction"], "push rbp");
        assert_eq!(result["entry_disassembly"]["stop_reason"], "control_flow_boundary");
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app examina dependencias").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("libc.so.6") && output.contains("push rbp"), "{output}");
        bytes[192] = 0xc3;
        bytes[320..326].copy_from_slice(&[0xe8,0x7b,0xff,0xff,0xff,0xc3]);
        let cross_window = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["edges"][0]["to"], 0x10c0);
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["edges"][0]["within_window"], false);
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["candidate_blocks"][0]["start_address"], 0x10c0);
        bytes[18..20].copy_from_slice(&183u16.to_le_bytes());
        bytes[320..328].copy_from_slice(&[0x1f,0x20,0x03,0xd5,0xc0,0x03,0x5f,0xd6]);
        let arm = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(arm["entry_disassembly"]["architecture"], "ARM64");
        assert_eq!(arm["entry_disassembly"]["stop_reason"], "control_flow_boundary");
        bytes[68..72].copy_from_slice(&4u32.to_le_bytes());
        let non_executable = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(non_executable["entry_disassembly_error"].as_str().unwrap().contains("not executable"));
        bytes[68..72].copy_from_slice(&5u32.to_le_bytes());
        bytes[120..124].copy_from_slice(&1u32.to_le_bytes());
        bytes[128..136].copy_from_slice(&0u64.to_le_bytes());
        bytes[136..144].copy_from_slice(&0x1000u64.to_le_bytes());
        bytes[152..160].copy_from_slice(&512u64.to_le_bytes());
        let overlap = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(overlap["entry_disassembly_error"].as_str().unwrap().contains("Ambiguous"));
        bytes[120..124].copy_from_slice(&2u32.to_le_bytes());
        bytes[128..136].copy_from_slice(&200u64.to_le_bytes());
        bytes[152..160].copy_from_slice(&64u64.to_le_bytes());
        bytes[208..216].copy_from_slice(&40u64.to_le_bytes());
        let bad = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(bad["dependencies_error"].as_str().unwrap().contains("bounds"));
    }

    #[test]
    fn reads_big_endian_elf32_and_rejects_truncated_table() {
        let mut bytes = [0u8; 52];
        bytes[..6].copy_from_slice(b"\x7fELF\x01\x02");
        bytes[24..28].copy_from_slice(&0x1234u32.to_be_bytes());
        let result = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(result["entry_point"], 0x1234);
        bytes[28..32].copy_from_slice(&52u32.to_be_bytes());
        bytes[42..44].copy_from_slice(&32u16.to_be_bytes());
        bytes[44..46].copy_from_slice(&1u16.to_be_bytes());
        assert!(inspect(&mut Cursor::new(&bytes), bytes.len() as u64).is_err());
    }
}

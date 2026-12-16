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

fn symbol_tables(file: &mut (impl Read + Seek), size: u64, header: &[u8], wide: bool, le: bool) -> Result<Value, String> {
    let (offset, width, count) = if wide { (u64at(header,40,le),u16at(header,58,le),u16at(header,60,le)) }
        else { (u64::from(u32at(header,32,le)),u16at(header,46,le),u16at(header,48,le)) };
    if count == 0 && offset == 0 { return Ok(json!({"tables":[],"truncated":false,"available":false})); }
    if count == 0 { return Err("Extended ELF section counts are not supported".into()); }
    let minimum = if wide {64u16} else {40};
    if width < minimum || offset.checked_add(u64::from(width) * u64::from(count)).is_none_or(|end| end > size) { return Err("ELF section table exceeds file bounds".into()); }
    let read_section = |file: &mut _, index: u32| -> Result<[u8;64],String> {
        if index >= u32::from(count) { return Err("ELF linked section index out of bounds".into()); }
        let mut b = [0u8;64];
        read(file,size,offset + u64::from(index) * u64::from(width), &mut b[..usize::from(minimum)])?;
        Ok(b)
    };
    let mut tables = Vec::new();
    let mut truncated = count > 512;
    for i in 0..u32::from(count).min(512) {
        let section = read_section(file, i)?;
        let kind = u32at(&section,4,le);
        if kind != 2 && kind != 11 { continue; }
        if tables.len() == 2 { truncated = true; break; }
        let result = (|| -> Result<Value,String> {
            let (data_offset, data_size, link, entry_size) = if wide { (u64at(&section,24,le),u64at(&section,32,le),u32at(&section,40,le),u64at(&section,56,le)) }
                else { (u64::from(u32at(&section,16,le)),u64::from(u32at(&section,20,le)),u32at(&section,24,le),u64::from(u32at(&section,36,le))) };
            let expected = if wide {24u64} else {16};
            if entry_size < expected || data_size % entry_size != 0 || data_offset.checked_add(data_size).is_none_or(|end| end > size) { return Err("Invalid ELF symbol table bounds or entry size".into()); }
            let strings = read_section(file,link)?;
            if u32at(&strings,4,le) != 3 { return Err("ELF symbols do not link to a string table".into()); }
            let (strings_offset, strings_size) = if wide { (u64at(&strings,24,le),u64at(&strings,32,le)) }
                else { (u64::from(u32at(&strings,16,le)),u64::from(u32at(&strings,20,le))) };
            if strings_offset.checked_add(strings_size).is_none_or(|end| end > size) { return Err("ELF string table exceeds file bounds".into()); }
            let total = data_size / entry_size;
            let mut entries = Vec::new();
            for index in 0..total.min(128) {
                let mut item = [0u8;24];
                read(file,size,data_offset + index * entry_size,&mut item[..expected as usize])?;
                let name_index = u64::from(u32at(&item,0,le));
                let (info,other,section_index,value,symbol_size) = if wide { (item[4],item[5],u16at(&item,6,le),u64at(&item,8,le),u64at(&item,16,le)) }
                    else { (item[12],item[13],u16at(&item,14,le),u64::from(u32at(&item,4,le)),u64::from(u32at(&item,8,le))) };
                let mut symbol = json!({"index":index,"binding":info >> 4,"type":info & 15,"visibility":other & 3,"section_index":section_index,"value":value,"size":symbol_size});
                if name_index == 0 { symbol["name"] = json!(""); }
                else if name_index >= strings_size { symbol["name_error"] = json!("ELF symbol name index out of bounds"); }
                else {
                    let mut name = vec![0; (strings_size-name_index).min(512) as usize];
                    read(file,size,strings_offset+name_index,&mut name)?;
                    match name.iter().position(|&b| b == 0) {
                        Some(end) => match std::str::from_utf8(&name[..end]) { Ok(s)=>symbol["name"]=json!(s),Err(_)=>symbol["name_error"]=json!("Symbol name is not UTF-8") },
                        None => symbol["name_error"] = json!("Symbol name is unterminated or exceeds limit"),
                    }
                }
                entries.push(symbol);
            }
            Ok(json!({"section_index":i,"kind":if kind==11 {"dynamic"} else {"static"},"entries":entries,"total":total,"truncated":total>128}))
        })();
        tables.push(match result { Ok(table)=>table, Err(error)=>json!({"section_index":i,"error":error}) });
    }
    Ok(json!({"tables":tables,"truncated":truncated,"available":true,
        "limitations":"Section-based symbol tables only; stripped files may omit sections and symbols. Symbol values may be relative and do not establish execution."}))
}

fn annotate_symbols(code: &mut Value, tables: &Value) {
    let mut addresses = std::collections::HashMap::<u64, Vec<String>>::new();
    if let Some(tables) = tables["tables"].as_array() {
        for table in tables {
            if let Some(entries) = table["entries"].as_array() {
                for entry in entries {
                    let section = entry["section_index"].as_u64().unwrap_or(0);
                    if entry["type"] != 2 || section == 0 || section >= 0xff00 { continue; }
                    let (Some(address), Some(name)) = (entry["value"].as_u64(), entry["name"].as_str()) else { continue };
                    if name.is_empty() { continue; }
                    let names = addresses.entry(address).or_default();
                    if !names.iter().any(|existing| existing == name) { names.push(name.to_owned()); }
                }
            }
        }
    }
    fn annotate_block(block: &mut Value, addresses: &std::collections::HashMap<u64, Vec<String>>) {
        if let Some(names) = block["start_address"].as_u64().and_then(|address| addresses.get(&address)) {
            block["symbol_candidates"] = json!(names);
        }
        if let Some(instructions) = block["instructions"].as_array_mut() {
            for instruction in instructions {
                if let Some(names) = instruction["direct_target"].as_u64().and_then(|address| addresses.get(&address)) {
                    instruction["target_symbol_candidates"] = json!(names);
                }
            }
        }
    }
    annotate_block(code, &addresses);
    if let Some(blocks) = code["reference_trace"]["candidate_blocks"].as_array_mut() {
        for block in blocks { annotate_block(block, &addresses); }
    }
    if let Some(edges) = code["reference_trace"]["edges"].as_array_mut() {
        for edge in edges {
            if let Some(names) = edge["to"].as_u64().and_then(|address| addresses.get(&address)) { edge["target_symbol_candidates"] = json!(names); }
        }
    }
}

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
    inspect_at(file,size,None)
}

pub fn inspect_at(file: &mut (impl Read + Seek), size: u64, code_address: Option<u64>) -> Result<Value, String> {
    inspect_mode(file, size, super::NativeMode::Inspect(code_address))
}

pub fn inspect_mode(file: &mut (impl Read + Seek), size: u64, mode: super::NativeMode) -> Result<Value, String> {
    let code_address = mode.address();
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
        if !mode.dependencies_only() {
            output.push(json!({"index":index,"type":kind,"file_offset":offset,"file_size":file_size,"virtual_address":address,"memory_size":memory_size,
                "file_range_valid":offset.checked_add(file_size).is_some_and(|v| v <= size),"readable":flags & 4 != 0,"writable":flags & 2 != 0,"executable":flags & 1 != 0}));
        }
        segments.push(Segment {kind,offset,address,file_size,executable: flags & 1 != 0});
    }
    let mut result = json!({"entry_point":entry,"program_header_count":count,"segments":output,"truncated":count>128,
        "limitations":"Static program headers, bounded symbols and dependencies, and entry-point instructions where supported; relocations are not analyzed."});
    if count > 128 { result["dependencies_error"] = json!("Program header limit prevents reliable dependency mapping"); }
    else { match dependencies(file,size,&segments,wide,le) { Ok(value)=>result["dependencies"]=value, Err(error)=>result["dependencies_error"]=json!(error) } }
    if mode.dependencies_only() {
        result["segments"] = Value::Null;
        return Ok(result);
    }
    match symbol_tables(file,size,&header,wide,le) { Ok(value)=>result["symbol_tables"]=value, Err(error)=>result["symbol_tables_error"]=json!(error) }
    let machine = u16at(&header,18,le);
    let start = code_address.unwrap_or(entry);
    if count <= 128 && (start != 0 || code_address.is_some()) && le && matches!((machine,wide), (3,false) | (62,true) | (183,true)) {
        let decode = (|| -> Result<Value, String> {
            let mut selected = None;
            for segment in segments.iter().filter(|s| s.kind == 1) {
                if start < segment.address { continue; }
                let delta = start - segment.address;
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
            Ok(super::trace::inspect(&bytes, start, |data, address| if machine == 183 { super::arm64::disassemble(data, address) } else { super::x86::disassemble(data, if wide {64} else {32}, address) }, |target| {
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
        let field = if code_address.is_some() { "code_disassembly" } else { "entry_disassembly" };
        let error_field = if code_address.is_some() { "code_disassembly_error" } else { "entry_disassembly_error" };
        match decode { Ok(mut value)=>{
            if matches!(u16at(&header,16,le), 2 | 3) { annotate_symbols(&mut value, &result["symbol_tables"]); }
            result[field]=value;
        }, Err(error)=>result[error_field]=json!(error) }
    } else if code_address.is_some() {
        result["code_disassembly_error"] = json!("Targeted code inspection is unavailable for this ELF architecture or program header count.");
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
        crate::rea::dependencies::check_chat(project.path(), "app", "libc.so.6");
        assert!(ok && output.contains("libc.so.6") && output.contains("push rbp"), "{output}");
        bytes[192] = 0xc3;
        bytes[320..326].copy_from_slice(&[0xe8,0x7b,0xff,0xff,0xff,0xc3]);
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok);
        let view = super::super::method_view::preview("inspect_binary", &output).unwrap();
        assert!(view.kind == crate::rea::method_view::PreviewKind::Assembly && view.text.contains("call"));
        let follow = crate::actions::rea_initial_action(&view.targets[0].command).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &follow);
        assert!(ok);
        let next = super::super::method_view::preview("inspect_binary", &output).unwrap();
        assert!(next.text.starts_with("0x10c0  ret"));
        let cross_window = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["edges"][0]["to"], 0x10c0);
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["edges"][0]["within_window"], false);
        assert_eq!(cross_window["entry_disassembly"]["reference_trace"]["candidate_blocks"][0]["start_address"], 0x10c0);
        bytes.resize(784, 0);
        bytes[16..18].copy_from_slice(&2u16.to_le_bytes());
        bytes[40..48].copy_from_slice(&512u64.to_le_bytes());
        bytes[58..60].copy_from_slice(&64u16.to_le_bytes());
        bytes[60..62].copy_from_slice(&3u16.to_le_bytes());
        bytes[580..584].copy_from_slice(&11u32.to_le_bytes());
        bytes[600..608].copy_from_slice(&704u64.to_le_bytes());
        bytes[608..616].copy_from_slice(&48u64.to_le_bytes());
        bytes[616..620].copy_from_slice(&2u32.to_le_bytes());
        bytes[632..640].copy_from_slice(&24u64.to_le_bytes());
        bytes[644..648].copy_from_slice(&3u32.to_le_bytes());
        bytes[664..672].copy_from_slice(&752u64.to_le_bytes());
        bytes[672..680].copy_from_slice(&16u64.to_le_bytes());
        bytes[728..732].copy_from_slice(&1u32.to_le_bytes());
        bytes[732] = 0x12;
        bytes[734..736].copy_from_slice(&1u16.to_le_bytes());
        bytes[736..744].copy_from_slice(&0x10c0u64.to_le_bytes());
        bytes[753..760].copy_from_slice(b"target\0");
        let labeled = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(labeled["entry_disassembly"]["reference_trace"]["edges"][0]["target_symbol_candidates"][0], "target");
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let request = r#"<programming-with-anything-tool>{"name":"inspect_binary","arguments":{"path":"/workspace/app","code_address":4288}}</programming-with-anything-tool>"#;
        let parsed = crate::actions::parse_reply(request);
        assert_eq!(parsed.actions.len(), 1);
        let (ok, output) = crate::flow::run_step(project.path(), &parsed.actions[0]);
        assert!(ok && output.contains("code_disassembly") && output.contains("target"), "{output}");
        let targeted = inspect_at(&mut Cursor::new(&bytes), bytes.len() as u64, Some(0x10c0)).unwrap();
        assert_eq!(targeted["entry_point"], 0x1140);
        assert_eq!(targeted["code_disassembly"]["start_address"], 0x10c0);
        assert_eq!(targeted["code_disassembly"]["symbol_candidates"][0], "target");
        let invalid = inspect_at(&mut Cursor::new(&bytes), bytes.len() as u64, Some(0x9999)).unwrap();
        assert!(invalid["code_disassembly_error"].as_str().unwrap().contains("file-backed"));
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

    #[test]
    fn reads_bounded_elf64_symbol_table_and_validates_links() {
        let mut bytes = vec![0u8; 352];
        bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
        bytes[40..48].copy_from_slice(&64u64.to_le_bytes());
        bytes[58..60].copy_from_slice(&64u16.to_le_bytes());
        bytes[60..62].copy_from_slice(&3u16.to_le_bytes());
        bytes[132..136].copy_from_slice(&11u32.to_le_bytes());
        bytes[152..160].copy_from_slice(&256u64.to_le_bytes());
        bytes[160..168].copy_from_slice(&48u64.to_le_bytes());
        bytes[168..172].copy_from_slice(&2u32.to_le_bytes());
        bytes[184..192].copy_from_slice(&24u64.to_le_bytes());
        bytes[196..200].copy_from_slice(&3u32.to_le_bytes());
        bytes[216..224].copy_from_slice(&304u64.to_le_bytes());
        bytes[224..232].copy_from_slice(&16u64.to_le_bytes());
        bytes[280..284].copy_from_slice(&1u32.to_le_bytes());
        bytes[284] = 0x12;
        bytes[286..288].copy_from_slice(&1u16.to_le_bytes());
        bytes[288..296].copy_from_slice(&0x1234u64.to_le_bytes());
        bytes[305..311].copy_from_slice(b"hello\0");
        let result = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(result["symbol_tables"]["tables"][0]["kind"], "dynamic");
        assert_eq!(result["symbol_tables"]["tables"][0]["entries"][1]["name"], "hello");
        assert_eq!(result["symbol_tables"]["tables"][0]["entries"][1]["type"], 2);
        assert_eq!(result["symbol_tables"]["tables"][0]["entries"][1]["value"], 0x1234);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("libsample.so"), &bytes).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/libsample.so encuentra símbolos").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("hello") && output.contains("symbol_tables"), "{output}");
        bytes[168..172].copy_from_slice(&99u32.to_le_bytes());
        let bad = inspect(&mut Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert!(bad["symbol_tables"]["tables"][0]["error"].as_str().unwrap().contains("bounds"));
    }

    #[test]
    fn labels_exact_defined_function_addresses_without_guessing() {
        let tables = json!({"tables":[{"entries":[
            {"name":"caller","value":4096,"type":2,"section_index":1},
            {"name":"target","value":8192,"type":2,"section_index":1},
            {"name":"alias","value":8192,"type":2,"section_index":2},
            {"name":"target","value":8192,"type":2,"section_index":1},
            {"name":"external","value":8192,"type":2,"section_index":0},
            {"name":"object","value":8192,"type":1,"section_index":1},
            {"name":"absolute","value":8192,"type":2,"section_index":65521}
        ]}]});
        let mut code = json!({"start_address":4096,"instructions":[{"address":4096,"direct_target":8192}],
            "reference_trace":{"edges":[{"from":4096,"to":8192}],"candidate_blocks":[{"start_address":8192,"instructions":[]}]}});
        annotate_symbols(&mut code, &tables);
        assert_eq!(code["symbol_candidates"], json!(["caller"]));
        assert_eq!(code["instructions"][0]["target_symbol_candidates"], json!(["target","alias"]));
        assert_eq!(code["reference_trace"]["edges"][0]["target_symbol_candidates"], json!(["target","alias"]));
        assert_eq!(code["reference_trace"]["candidate_blocks"][0]["symbol_candidates"], json!(["target","alias"]));
    }

    #[test]
    #[ignore = "requires an external ELF path in PWA_REA_ELF_TEST_PATH"]
    fn inspects_external_elf_symbol_tables() {
        let path = std::env::var_os("PWA_REA_ELF_TEST_PATH").expect("set PWA_REA_ELF_TEST_PATH");
        let mut file = std::fs::File::open(path).unwrap();
        let size = file.metadata().unwrap().len();
        let result = inspect(&mut file, size).unwrap();
        assert!(result["symbol_tables"]["tables"].as_array().is_some_and(|tables| tables.iter().any(|table| table["entries"].as_array().is_some_and(|entries| !entries.is_empty()))), "{result}");
    }
}

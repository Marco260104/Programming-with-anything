#[path = "rea_pe_version.rs"]
mod version;

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

fn read_at(file: &mut (impl Read + Seek), size: u64, offset: u64, buf: &mut [u8]) -> Result<(), String> {
    if offset.checked_add(buf.len() as u64).is_none_or(|end| end > size) {
        return Err("PE header exceeds file bounds".into());
    }
    file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    file.read_exact(buf).map_err(|e| e.to_string())
}

fn u16le(b: &[u8], at: usize) -> u16 { u16::from_le_bytes([b[at], b[at + 1]]) }
fn u32le(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }

struct Section { rva: u32, raw_offset: u32, raw_size: u32, executable: bool }

fn rva_offset(sections: &[Section], size: u64, rva: u32, length: u64) -> Result<u64, String> {
    let mut found = None;
    for s in sections {
        if rva < s.rva { continue; }
        let delta = u64::from(rva - s.rva);
        if delta.checked_add(length).is_none_or(|end| end > u64::from(s.raw_size)) { continue; }
        let offset = u64::from(s.raw_offset) + delta;
        if offset.checked_add(length).is_none_or(|end| end > size) { continue; }
        if found.replace(offset).is_some() { return Err("Ambiguous PE RVA mapping".into()); }
    }
    found.ok_or_else(|| "PE RVA is outside file-backed sections".into())
}

fn read_rva(file: &mut (impl Read + Seek), size: u64, sections: &[Section], rva: u32, buf: &mut [u8]) -> Result<(), String> {
    let offset = rva_offset(sections, size, rva, buf.len() as u64)?;
    read_at(file, size, offset, buf)
}

fn name_at(file: &mut (impl Read + Seek), size: u64, sections: &[Section], rva: u32) -> Result<String, String> {
    let mut bytes = Vec::new();
    for i in 0..256u32 {
        let mut b = [0u8; 1];
        read_rva(file, size, sections, rva.checked_add(i).ok_or("PE name overflow")?, &mut b)?;
        if b[0] == 0 { return String::from_utf8(bytes).map_err(|_| "Invalid PE import name encoding".into()); }
        if !b[0].is_ascii_graphic() { return Err("Invalid PE import name".into()); }
        bytes.push(b[0]);
    }
    Err("PE import name exceeds limit".into())
}

fn imports(file: &mut (impl Read + Seek), size: u64, sections: &[Section], dir: u32, dir_size: u32, symbol_is_64: Option<bool>) -> Result<Value, String> {
    let mut libraries = Vec::new();
    let mut terminated = false;
    let mut truncated = false;
    for index in 0..(dir_size / 20).min(64) {
        let at = dir.checked_add(index * 20).ok_or("PE import directory overflow")?;
        let mut descriptor = [0u8; 20];
        read_rva(file, size, sections, at, &mut descriptor)?;
        if descriptor.iter().all(|&b| b == 0) { terminated = true; break; }
        let name = name_at(file, size, sections, u32le(&descriptor, 12))?;
        let Some(is_64) = symbol_is_64 else {
            libraries.push(json!({"library":name}));
            continue;
        };
        let original = u32le(&descriptor, 0);
        let iat = u32le(&descriptor, 16);
        let thunk = if original == 0 { iat } else { original };
        if thunk == 0 { return Err("PE import lookup table is missing".into()); }
        let width = if is_64 { 8u32 } else { 4u32 };
        let mut symbols = Vec::new();
        let mut symbols_terminated = false;
        for n in 0..128u32 {
            let mut value = [0u8; 8];
            read_rva(file, size, sections, thunk.checked_add(n * width).ok_or("PE import lookup overflow")?, &mut value[..width as usize])?;
            let value = u64::from_le_bytes(value);
            if value == 0 { symbols_terminated = true; break; }
            let ordinal_bit = if is_64 { 1u64 << 63 } else { 1u64 << 31 };
            let slot = iat.checked_add(n * width).filter(|_| iat != 0).filter(|&rva| rva_offset(sections,size,rva,u64::from(width)).is_ok());
            if value & ordinal_bit != 0 { symbols.push(json!({"ordinal":value & 0xffff,"iat_rva":slot})); }
            else {
                let address = u32::try_from(value).map_err(|_| "Invalid PE import name RVA")?;
                let mut hint = [0u8; 2];
                read_rva(file, size, sections, address, &mut hint)?;
                let symbol = name_at(file, size, sections, address.checked_add(2).ok_or("PE import name overflow")?)?;
                symbols.push(json!({"name":symbol,"hint":u16le(&hint,0),"iat_rva":slot}));
            }
        }
        if !symbols_terminated { truncated = true; }
        libraries.push(json!({"library":name,"symbols":symbols,"symbols_truncated":!symbols_terminated}));
    }
    if !terminated { truncated = true; }
    Ok(json!({"libraries":libraries,"truncated":truncated,"limitations":"Static standard imports only; delay-loaded and dynamically resolved symbols are not included."}))
}

fn exports(file: &mut (impl Read + Seek), size: u64, sections: &[Section], dir: u32, dir_size: u32) -> Result<Value, String> {
    let mut header = [0u8; 40];
    read_rva(file, size, sections, dir, &mut header)?;
    let base = u32le(&header, 16);
    let function_count = u32le(&header, 20);
    let name_count = u32le(&header, 24);
    let functions = u32le(&header, 28);
    let names = u32le(&header, 32);
    let ordinals = u32le(&header, 36);
    let max_functions = function_count.min(128);
    let mut labels = vec![Vec::<String>::new(); max_functions as usize];
    for i in 0..name_count.min(256) {
        let mut index = [0u8; 2];
        read_rva(file, size, sections, ordinals.checked_add(i * 2).ok_or("PE export ordinal overflow")?, &mut index)?;
        let index = u32::from(u16le(&index, 0));
        if index >= function_count { return Err("PE export ordinal index out of bounds".into()); }
        if index >= max_functions { continue; }
        let mut pointer = [0u8; 4];
        read_rva(file, size, sections, names.checked_add(i * 4).ok_or("PE export name overflow")?, &mut pointer)?;
        labels[index as usize].push(name_at(file, size, sections, u32le(&pointer, 0))?);
    }
    let mut entries = Vec::new();
    let end = u64::from(dir) + u64::from(dir_size);
    for i in 0..max_functions {
        let mut pointer = [0u8; 4];
        read_rva(file, size, sections, functions.checked_add(i * 4).ok_or("PE export address overflow")?, &mut pointer)?;
        let rva = u32le(&pointer, 0);
        if rva == 0 { continue; }
        let ordinal = base.checked_add(i).ok_or("PE export ordinal overflow")?;
        let mut item = json!({"ordinal":ordinal,"names":labels[i as usize],"rva":rva});
        if u64::from(rva) >= u64::from(dir) && u64::from(rva) < end {
            item["forwarder"] = json!(name_at(file, size, sections, rva)?);
        }
        entries.push(item);
    }
    Ok(json!({"entries":entries,"function_count":function_count,"name_count":name_count,
        "truncated":function_count > max_functions || name_count > 256,
        "limitations":"Static export table only; exported addresses and forwarders are not executed or validated as code."}))
}

fn annotate_imports(code: &mut Value, imports: &Value, base: u64) {
    let mut slots = std::collections::HashMap::<u64, Option<Value>>::new();
    if let Some(libraries) = imports["libraries"].as_array() {
        for library in libraries {
            if let Some(symbols) = library["symbols"].as_array() {
                for symbol in symbols {
                    let Some(address) = symbol["iat_rva"].as_u64().and_then(|rva| base.checked_add(rva)) else { continue };
                    let info = json!({"library":library["library"],"name":symbol["name"],"ordinal":symbol["ordinal"],"iat_address":address,
                        "limitations":"Static IAT reference; the runtime destination may differ."});
                    slots.entry(address).and_modify(|v| *v = None).or_insert(Some(info));
                }
            }
        }
    }
    fn annotate(block: &mut Value, slots: &std::collections::HashMap<u64, Option<Value>>) {
        if let Some(instructions) = block["instructions"].as_array_mut() {
            for instruction in instructions {
                let Some(address) = instruction["indirect_memory_address"].as_u64() else { continue };
                match slots.get(&address) {
                    Some(Some(info)) => instruction["import_reference"] = info.clone(),
                    Some(None) => instruction["import_resolution_error"] = json!("Ambiguous IAT slot"),
                    None => {}
                }
            }
        }
    }
    annotate(code, &slots);
    if let Some(blocks) = code["reference_trace"]["candidate_blocks"].as_array_mut() {
        for block in blocks { annotate(block, &slots); }
    }
}

#[cfg(test)]
pub fn inspect(file: &mut (impl Read + Seek), size: u64, offset: u64, coff: &[u8; 24]) -> Result<Value, String> {
    inspect_at(file, size, offset, coff, None)
}

#[cfg(test)]
pub fn inspect_at(file: &mut (impl Read + Seek), size: u64, offset: u64, coff: &[u8; 24], code_address: Option<u64>) -> Result<Value, String> {
    inspect_mode(file, size, offset, coff, super::NativeMode::Inspect(code_address))
}

pub fn inspect_mode(file: &mut (impl Read + Seek), size: u64, offset: u64, coff: &[u8; 24], mode: super::NativeMode) -> Result<Value, String> {
    let code_address = mode.address();
    let count = u16le(coff, 6);
    let optional_size = u16le(coff, 20) as u64;
    let optional_offset = offset.checked_add(24).ok_or("PE offset overflow")?;
    let section_offset = optional_offset.checked_add(optional_size).ok_or("PE offset overflow")?;
    if section_offset.checked_add(u64::from(count) * 40).is_none_or(|end| end > size) {
        return Err("PE section table exceeds file bounds".into());
    }
    let mut optional = [0u8; 32];
    let mut result = json!({"section_count":count,"section_list_truncated":count > 96,
        "limitations":"Static headers and bounded imports and exports; signatures and code semantics are not validated."});
    let mut entry = None;
    let mut image_base = None;
    let machine = u16le(coff, 4);
    let mut resource_directory = None;
    let mut import_directory = None;
    let mut export_directory = None;
    if optional_size >= 32 {
        read_at(file, size, optional_offset, &mut optional)?;
        match u16le(&optional, 0) {
            0x10b | 0x20b => {
                let is_64 = u16le(&optional, 0) == 0x20b;
                let (count_offset, directory_offset) = if is_64 { (108u64, 120u64) } else { (92, 104) };
                if optional_size >= count_offset + 4 {
                    let mut dirs = [0u8; 4];
                    read_at(file, size, optional_offset + count_offset, &mut dirs)?;
                    if u32le(&dirs, 0) > 0 && optional_size >= directory_offset {
                        let mut directory = [0u8; 8];
                        read_at(file, size, optional_offset + directory_offset - 8, &mut directory)?;
                        export_directory = Some((u32le(&directory, 0), u32le(&directory, 4)));
                    }
                    if u32le(&dirs, 0) > 2 && optional_size >= directory_offset + 16 {
                        let mut directory = [0u8; 8];
                        read_at(file, size, optional_offset + directory_offset + 8, &mut directory)?;
                        resource_directory = Some((u32le(&directory, 0), u32le(&directory, 4)));
                    }
                    if u32le(&dirs, 0) > 1 && optional_size >= directory_offset + 8 {
                        let mut directory = [0u8; 8];
                        read_at(file, size, optional_offset + directory_offset, &mut directory)?;
                        import_directory = Some((u32le(&directory, 0), u32le(&directory, 4), is_64));
                    }
                }
                entry = Some(u32le(&optional, 16));
                image_base = Some(if is_64 { u64::from_le_bytes(optional[24..32].try_into().unwrap()) } else { u64::from(u32le(&optional, 28)) });
                result["optional_header"] = json!({"format":if is_64 { "PE32+" } else { "PE32" },
                    "entry_point_rva":entry,
                    "image_base":if is_64 { u64::from_le_bytes(optional[24..32].try_into().unwrap()) } else { u64::from(u32le(&optional, 28)) }});
            }
            value => result["optional_header_error"] = json!(format!("Unsupported PE optional header magic 0x{value:04x}")),
        }
    } else if optional_size != 0 {
        result["optional_header_error"] = json!("PE optional header is too short");
    }
    let mut sections = Vec::new();
    let mut mappings = Vec::new();
    let mut entry_matches = Vec::new();
    for index in 0..count.min(96) {
        let mut section = [0u8; 40];
        read_at(file, size, section_offset + u64::from(index) * 40, &mut section)?;
        let name_end = section[..8].iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&section[..name_end]).into_owned();
        let virtual_size = u32le(&section, 8);
        let rva = u32le(&section, 12);
        let raw_size = u32le(&section, 16);
        let raw_offset = u32le(&section, 20);
        let flags = u32le(&section, 36);
        mappings.push(Section { rva, raw_offset, raw_size, executable:flags & 0x20000000 != 0 });
        if entry.is_some_and(|e| e != 0 && u64::from(e) >= u64::from(rva) && u64::from(e) < u64::from(rva) + u64::from(virtual_size.max(raw_size))) {
            entry_matches.push(index);
        }
        if !mode.dependencies_only() {
            sections.push(json!({"index":index,"name":name,"virtual_address":rva,"virtual_size":virtual_size,
                "file_offset":raw_offset,"file_size":raw_size,
                "file_range_valid":raw_size == 0 || u64::from(raw_offset) + u64::from(raw_size) <= size,
                "characteristics":format!("0x{flags:08x}"),"readable":flags & 0x40000000 != 0,
                "writable":flags & 0x80000000 != 0,"executable":flags & 0x20000000 != 0}));
        }
    }
    if !mode.dependencies_only() { result["sections"] = Value::Array(sections); }
    if let Some((rva, length)) = resource_directory.filter(|(r, _)| *r != 0 && count <= 96) {
        match version::inspect(file, size, &mappings, rva, length) {
            Ok(Some(info)) => result["version_info"] = info,
            Ok(None) => {}
            Err(error) => result["version_error"] = json!(error),
        }
    }
    if let Some((rva, length)) = export_directory.filter(|_| !mode.dependencies_only()) {
        if rva == 0 && length == 0 { result["exports"] = json!({"entries":[],"truncated":false}); }
        else if rva == 0 || length < 40 { result["exports_error"] = json!("Invalid PE export directory"); }
        else if count > 96 { result["exports_error"] = json!("Section limit prevents reliable export mapping"); }
        else {
            match exports(file, size, &mappings, rva, length) {
                Ok(value) => result["exports"] = value,
                Err(error) => result["exports_error"] = json!(error),
            }
        }
    }
    if let Some((rva, length, is_64)) = import_directory {
        if rva == 0 && length == 0 { result["imports"] = json!({"libraries":[],"truncated":false}); }
        else if rva == 0 || length < 20 { result["imports_error"] = json!("Invalid PE import directory"); }
        else if count > 96 { result["imports_error"] = json!("Section limit prevents reliable import mapping"); }
        else {
            match imports(file, size, &mappings, rva, length, (!mode.dependencies_only()).then_some(is_64)) {
                Ok(value) => result["imports"] = value,
                Err(error) => result["imports_error"] = json!(error),
            }
        }
    }
    if mode.dependencies_only() { return Ok(result); }
    if count <= 96 && entry_matches.len() == 1 { result["entry_section_index"] = json!(entry_matches[0]); }
    if entry_matches.len() > 1 { result["entry_section_error"] = json!("Entry point overlaps multiple sections"); }
    if count <= 96 && matches!(machine, 0x14c | 0x8664 | 0xaa64) {
        if let Some(base) = image_base.filter(|_| code_address.is_some() || entry.is_some_and(|rva| rva != 0)) {
            let decode = (|| -> Result<Value, String> {
                let rva = match code_address {
                    Some(address) => u32::try_from(address.checked_sub(base).ok_or("Target precedes PE image base")?).map_err(|_| "Target exceeds PE address range")?,
                    None => entry.ok_or("PE entry point is unavailable")?,
                };
                let offset = rva_offset(&mappings, size, rva, 1)?;
                let section = mappings.iter().find(|s| rva >= s.rva && u64::from(rva - s.rva) < u64::from(s.raw_size)).ok_or("Entry point is not file-backed")?;
                if !section.executable { return Err("Requested section is not executable".into()); }
                let available = (u64::from(section.raw_size) - u64::from(rva - section.rva)).min(size - offset).min(256);
                let mut bytes = vec![0; available as usize];
                read_at(file, size, offset, &mut bytes)?;
                let address = base.checked_add(u64::from(rva)).ok_or("Entry point address overflow")?;
                Ok(super::trace::inspect(&bytes, address, |data, ip| if machine == 0xaa64 { super::arm64::disassemble(data, ip) } else { super::x86::disassemble(data, if machine == 0x8664 {64} else {32}, ip) }, |target| {
                    let target_rva = u32::try_from(target.checked_sub(base).ok_or("Target precedes image base")?).map_err(|_| "Target exceeds PE address range")?;
                    let offset = rva_offset(&mappings, size, target_rva, 1)?;
                    let section = mappings.iter().find(|s| target_rva >= s.rva && u64::from(target_rva-s.rva) < u64::from(s.raw_size)).ok_or("Target is not file-backed")?;
                    if !section.executable { return Err("Target section is not executable".into()); }
                    let length = (u64::from(section.raw_size)-u64::from(target_rva-section.rva)).min(size-offset).min(256);
                    let mut data = vec![0; length as usize];
                    read_at(file,size,offset,&mut data)?;
                    Ok(data)
                }))
            })();
            let field = if code_address.is_some() { "code_disassembly" } else { "entry_disassembly" };
            let error_field = if code_address.is_some() { "code_disassembly_error" } else { "entry_disassembly_error" };
            match decode { Ok(mut value) => {
                annotate_imports(&mut value, &result["imports"], base);
                result[field] = value;
            }, Err(error) => result[error_field] = json!(error) }
        } else if code_address.is_some() {
            result["code_disassembly_error"] = json!("PE image base is unavailable");
        }
    } else if code_address.is_some() {
        result["code_disassembly_error"] = json!("Targeted inspection is unavailable for this PE architecture or section count");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_sections_and_entry_point_without_loading_section_contents() {
        let mut data = vec![0u8; 512];
        data[..2].copy_from_slice(b"MZ");
        data[60..64].copy_from_slice(&64u32.to_le_bytes());
        data[288..293].copy_from_slice(&[0x55,0x48,0x89,0xe5,0xc3]);
        data[64..68].copy_from_slice(b"PE\0\0");
        data[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        data[70..72].copy_from_slice(&1u16.to_le_bytes());
        data[84..86].copy_from_slice(&32u16.to_le_bytes());
        data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        data[104..108].copy_from_slice(&0x1010u32.to_le_bytes());
        data[112..120].copy_from_slice(&0x140000000u64.to_le_bytes());
        data[120..125].copy_from_slice(b".text");
        data[128..132].copy_from_slice(&0x80u32.to_le_bytes());
        data[132..136].copy_from_slice(&0x1000u32.to_le_bytes());
        data[136..140].copy_from_slice(&0x100u32.to_le_bytes());
        data[140..144].copy_from_slice(&256u32.to_le_bytes());
        data[156..160].copy_from_slice(&0x60000020u32.to_le_bytes());
        data[272..277].copy_from_slice(&[0x55,0x48,0x89,0xe5,0xc3]);
        let coff: [u8; 24] = data[64..88].try_into().unwrap();
        let result = inspect(&mut Cursor::new(&data), data.len() as u64, 64, &coff).unwrap();
        assert_eq!(result["optional_header"]["entry_point_rva"], 0x1010);
        assert_eq!(result["optional_header"]["image_base"], 0x140000000u64);
        assert_eq!(result["entry_section_index"], 0);
        assert_eq!(result["sections"][0]["name"], ".text");
        assert_eq!(result["sections"][0]["executable"], true);
        assert_eq!(result["sections"][0]["file_range_valid"], true);
        assert_eq!(result["entry_disassembly"]["instructions"][0]["instruction"], "push rbp");
        assert_eq!(result["entry_disassembly"]["stop_reason"], "control_flow_boundary");
        let address = 0x140001020u64;
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app.exe"), &data).unwrap();
        let tool = json!({"name":"inspect_binary","arguments":{"path":"/workspace/app.exe","code_address":address}});
        let parsed = crate::actions::parse_reply(&format!("<programming-with-anything-tool>{tool}</programming-with-anything-tool>"));
        let (ok, output) = crate::flow::run_step(project.path(), &parsed.actions[0]);
        assert!(ok && output.contains("code_disassembly") && output.contains("push rbp"), "{output}");
        data[288..292].copy_from_slice(&[0x48, 0x89, 0xc8, 0xc3]);
        std::fs::write(project.path().join("app.exe"), &data).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app.exe /addr 0x140001020").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok);
        let view = super::super::method_view::preview("inspect_binary", &output).unwrap();
        assert!(view.text.contains("mov rax,rcx"));
        assert_eq!(view.register_code.as_deref(), Some("rax = rcx;\nreturn;"));
        let targeted = inspect_at(&mut Cursor::new(&data), 512, 64, &coff, Some(address)).unwrap();
        assert_eq!(targeted["code_disassembly"]["start_address"], address);
        assert_eq!(targeted["optional_header"]["entry_point_rva"], 0x1010);
        for invalid in [0x1010, 0x140002000, u64::MAX] {
            let result = inspect_at(&mut Cursor::new(&data), 512, 64, &coff, Some(invalid)).unwrap();
            assert!(result["code_disassembly_error"].is_string());
        }
        let mut nonexec = data.clone();
        nonexec[156..160].fill(0);
        let denied = inspect_at(&mut Cursor::new(nonexec), 512, 64, &coff, Some(address)).unwrap();
        assert!(denied["code_disassembly_error"].as_str().unwrap().contains("not executable"));
        data[68..70].copy_from_slice(&0xaa64u16.to_le_bytes());
        data[272..280].copy_from_slice(&[0x1f,0x20,0x03,0xd5,0xc0,0x03,0x5f,0xd6]);
        let arm_coff: [u8; 24] = data[64..88].try_into().unwrap();
        let arm = inspect(&mut Cursor::new(&data), data.len() as u64, 64, &arm_coff).unwrap();
        assert_eq!(arm["entry_disassembly"]["architecture"], "ARM64");
        assert_eq!(arm["entry_disassembly"]["stop_reason"], "control_flow_boundary");
        assert!(inspect(&mut Cursor::new(&data), 130, 64, &coff).is_err());
        data[140..144].copy_from_slice(&500u32.to_le_bytes());
        let result = inspect(&mut Cursor::new(&data), data.len() as u64, 64, &coff).unwrap();
        assert_eq!(result["sections"][0]["file_range_valid"], false);
    }

    #[test]
    fn reads_named_and_ordinal_imports_and_rejects_bad_mappings() {
        let mut data = vec![0u8; 512];
        data[0..4].copy_from_slice(&0x1080u32.to_le_bytes());
        data[12..16].copy_from_slice(&0x1060u32.to_le_bytes());
        data[16..20].copy_from_slice(&0x1080u32.to_le_bytes());
        data[96..109].copy_from_slice(b"KERNEL32.dll\0");
        data[128..136].copy_from_slice(&0x10c0u64.to_le_bytes());
        data[136..144].copy_from_slice(&(0x8000000000000000u64 | 42).to_le_bytes());
        data[192..194].copy_from_slice(&7u16.to_le_bytes());
        data[194..206].copy_from_slice(b"CreateFileW\0");
        let mapping = [Section { rva:0x1000, raw_offset:0, raw_size:512, executable:false }];
        let result = imports(&mut Cursor::new(&data), data.len() as u64, &mapping, 0x1000, 40, Some(true)).unwrap();
        assert_eq!(result["libraries"][0]["library"], "KERNEL32.dll");
        assert_eq!(result["libraries"][0]["symbols"][0]["name"], "CreateFileW");
        assert_eq!(result["libraries"][0]["symbols"][0]["hint"], 7);
        assert_eq!(result["libraries"][0]["symbols"][0]["iat_rva"], 0x1080);
        assert_eq!(result["libraries"][0]["symbols"][1]["ordinal"], 42);
        assert_eq!(result["truncated"], false);
        let mut code = super::super::x86::disassemble(&[0xff,0x15,0x7a,0,0,0,0xc3],64,0x140001000);
        annotate_imports(&mut code, &result, 0x140000000);
        assert_eq!(code["instructions"][0]["import_reference"]["library"], "KERNEL32.dll");
        assert_eq!(code["instructions"][0]["import_reference"]["name"], "CreateFileW");
        let nested = code.clone();
        code["reference_trace"] = json!({"candidate_blocks":[nested]});
        annotate_imports(&mut code, &result, 0x140000000);
        assert_eq!(code["reference_trace"]["candidate_blocks"][0]["instructions"][0]["import_reference"]["name"], "CreateFileW");
        let duplicate = json!({"libraries":[{"library":"a","symbols":[{"name":"x","iat_rva":0x1080}]},{"library":"b","symbols":[{"name":"y","iat_rva":0x1080}]}]});
        let mut ambiguous = super::super::x86::disassemble(&[0xff,0x15,0x7a,0,0,0],64,0x140001000);
        annotate_imports(&mut ambiguous, &duplicate, 0x140000000);
        assert_eq!(ambiguous["instructions"][0]["import_resolution_error"], "Ambiguous IAT slot");
        let partial = imports(&mut Cursor::new(&data), data.len() as u64, &mapping, 0x1000, 20, Some(true)).unwrap();
        assert_eq!(partial["truncated"], true);
        assert!(imports(&mut Cursor::new(&data), data.len() as u64, &mapping, 0x1fff, 40, Some(true)).is_err());
        let overlapping = [Section { rva:0x1000, raw_offset:0, raw_size:512, executable:false }, Section { rva:0x1000, raw_offset:0, raw_size:512, executable:false }];
        assert!(imports(&mut Cursor::new(&data), data.len() as u64, &overlapping, 0x1000, 40, Some(true)).unwrap_err().contains("Ambiguous"));
    }

    #[test]
    fn reads_named_ordinal_and_forwarded_exports() {
        let mut data = vec![0u8; 512];
        for (at, value) in [(16, 10u32), (20, 2), (24, 1), (28, 0x1040), (32, 0x1050), (36, 0x1060), (64, 0x2000), (68, 0x1080), (80, 0x1070)] {
            data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        data[112..118].copy_from_slice(b"hello\0");
        data[128..141].copy_from_slice(b"OTHER.target\0");
        let mapping = [Section { rva:0x1000, raw_offset:0, raw_size:512, executable:false }];
        let result = exports(&mut Cursor::new(&data), data.len() as u64, &mapping, 0x1000, 0x100).unwrap();
        assert_eq!(result["entries"][0]["names"][0], "hello");
        assert_eq!(result["entries"][0]["ordinal"], 10);
        assert_eq!(result["entries"][1]["ordinal"], 11);
        assert_eq!(result["entries"][1]["forwarder"], "OTHER.target");
        data[96..98].copy_from_slice(&2u16.to_le_bytes());
        assert!(exports(&mut Cursor::new(&data), data.len() as u64, &mapping, 0x1000, 0x100).unwrap_err().contains("bounds"));
    }
}

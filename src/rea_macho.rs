use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};

pub fn matches(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some([0xce,0xfa,0xed,0xfe] | [0xcf,0xfa,0xed,0xfe] | [0xfe,0xed,0xfa,0xce] | [0xfe,0xed,0xfa,0xcf]))
}

pub fn matches_universal(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some([0xca,0xfe,0xba,0xbe] | [0xca,0xfe,0xba,0xbf]))
}

struct Slice<'a, T> { file: &'a mut T, start: u64, size: u64, position: u64 }
impl<T: Read + Seek> Read for Slice<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let available = (self.size - self.position).min(buf.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(self.start + self.position))?;
        let count = self.file.read(&mut buf[..available])?;
        self.position += count as u64;
        Ok(count)
    }
}
impl<T: Read + Seek> Seek for Slice<'_, T> {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let pos = match from { SeekFrom::Start(n) => i128::from(n), SeekFrom::Current(n) => i128::from(self.position) + i128::from(n), SeekFrom::End(n) => i128::from(self.size) + i128::from(n) };
        if pos < 0 || pos > i128::from(self.size) { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "slice seek outside bounds")); }
        self.position = pos as u64;
        Ok(self.position)
    }
}

fn read(file: &mut (impl Read + Seek), size: u64, offset: u64, out: &mut [u8]) -> Result<(), String> {
    if offset.checked_add(out.len() as u64).is_none_or(|end| end > size) { return Err("Mach-O data exceeds file bounds".into()); }
    file.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    file.read_exact(out).map_err(|e| e.to_string())
}
fn u32at(bytes: &[u8], at: usize, little: bool) -> u32 {
    let value = bytes[at..at + 4].try_into().unwrap();
    if little { u32::from_le_bytes(value) } else { u32::from_be_bytes(value) }
}
fn u64at(bytes: &[u8], at: usize, little: bool) -> u64 {
    let value = bytes[at..at + 8].try_into().unwrap();
    if little { u64::from_le_bytes(value) } else { u64::from_be_bytes(value) }
}

fn symbols(file: &mut (impl Read + Seek), size: u64, spec: [u32; 4], is_64: bool, little: bool) -> Result<Value, String> {
    let [symoff, count, stroff, strsize] = spec;
    let width = if is_64 { 16u64 } else { 12 };
    if u64::from(symoff).checked_add(u64::from(count) * width).is_none_or(|end| end > size)
        || u64::from(stroff).checked_add(u64::from(strsize)).is_none_or(|end| end > size) {
        return Err("Mach-O symbol or string table exceeds file bounds".into());
    }
    let mut entries = Vec::new();
    for index in 0..count.min(256) {
        let mut item = [0u8; 16];
        read(file, size, u64::from(symoff) + u64::from(index) * width, &mut item[..width as usize])?;
        let name_index = u32at(&item, 0, little);
        let kind = item[4];
        let mut symbol = json!({"index":index,"type":format!("0x{kind:02x}"),"debug":kind & 0xe0 != 0,
            "external":kind & 1 != 0,"private_external":kind & 0x10 != 0,"section_index":item[5],
            "value":if is_64 { u64at(&item,8,little) } else { u64::from(u32at(&item,8,little)) }});
        if name_index == 0 { symbol["name"] = json!(""); }
        else if name_index >= strsize { symbol["name_error"] = json!("String index out of bounds"); }
        else {
            let mut name = vec![0; (strsize - name_index).min(512) as usize];
            read(file, size, u64::from(stroff) + u64::from(name_index), &mut name)?;
            match name.iter().position(|&b| b == 0) {
                Some(end) => match std::str::from_utf8(&name[..end]) {
                    Ok(text) => symbol["name"] = json!(text),
                    Err(_) => symbol["name_error"] = json!("Symbol name is not UTF-8"),
                },
                None => symbol["name_error"] = json!("Symbol name is unterminated or exceeds limit"),
            }
        }
        entries.push(symbol);
    }
    Ok(json!({"entries":entries,"total":count,"truncated":count>256,
        "limitations":"Static symbol table only; names and values do not prove that code is reachable or executed."}))
}

pub fn inspect_universal(file: &mut (impl Read + Seek), size: u64, display: &str) -> Result<String, String> {
    universal_mode(file, size, display, super::NativeMode::Inspect(None))
}

pub fn universal_mode(file: &mut (impl Read + Seek), size: u64, display: &str, mode: super::NativeMode) -> Result<String, String> {
    let mut header = [0u8; 8];
    read(file, size, 0, &mut header)?;
    let wide = header[..4] == [0xca,0xfe,0xba,0xbf];
    if !matches_universal(&header) { return Err("Invalid universal Mach-O magic".into()); }
    let count = u32at(&header, 4, false);
    if count == 0 || count > 64 { return Err("Universal Mach-O architecture count outside inspection limits".into()); }
    let width = if wide { 32u64 } else { 20 };
    let table_end = 8 + u64::from(count) * width;
    if table_end > size { return Err("Universal Mach-O architecture table exceeds file".into()); }
    let mut records = Vec::new();
    for i in 0..count {
        let mut item = [0u8; 32];
        read(file, size, 8 + u64::from(i) * width, &mut item[..width as usize])?;
        let cpu = u32at(&item, 0, false);
        let subtype = u32at(&item, 4, false);
        let (offset, length, alignment) = if wide { (u64at(&item,8,false),u64at(&item,16,false),u32at(&item,24,false)) } else { (u64::from(u32at(&item,8,false)),u64::from(u32at(&item,12,false)),u32at(&item,16,false)) };
        if length == 0 || offset < table_end || offset.checked_add(length).is_none_or(|end| end > size) { return Err("Universal Mach-O slice exceeds file bounds".into()); }
        if alignment > 63 || offset % (1u64 << alignment) != 0 { return Err("Invalid universal Mach-O slice alignment".into()); }
        if records.iter().any(|&(_, _, start, len, _)| offset < start + len && start < offset + length) { return Err("Overlapping universal Mach-O slices".into()); }
        records.push((cpu, subtype, offset, length, alignment));
    }
    let mut slices = Vec::new();
    for (cpu, subtype, start, length, alignment) in records.into_iter().take(16) {
        let mut view = Slice { file: &mut *file, start, size:length, position:0 };
        let mut item = json!({"cpu_type":cpu,"cpu_subtype":subtype,"offset":start,"size":length,"alignment_exponent":alignment});
        match inspect_mode(&mut view, length, display, mode).and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string())) {
            Ok(value) => {
                let expected = match cpu { 7=>"x86",0x01000007=>"x86_64",12=>"ARM",0x0100000c=>"ARM64",_=>"unknown" };
                item["cpu_matches_header"] = if expected == "unknown" { Value::Null } else { json!(value["machine"] == expected) };
                item["analysis"] = value;
            }
            Err(error) => item["analysis_error"] = json!(error),
        }
        slices.push(item);
    }
    serde_json::to_string_pretty(&json!({"path":display,"format":"Universal Mach-O","size_bytes":size,"architecture_count":count,"truncated":count>16,
        "slices":slices,"limitations":"Static headers only; at most 16 slices are analyzed. Signatures, symbols and code semantics are not validated."})).map_err(|e| e.to_string())
}

pub fn inspect(file: &mut (impl Read + Seek), size: u64, display: &str) -> Result<String, String> {
    inspect_at(file, size, display, None)
}

pub fn inspect_at(file: &mut (impl Read + Seek), size: u64, display: &str, code_address: Option<u64>) -> Result<String, String> {
    inspect_mode(file, size, display, super::NativeMode::Inspect(code_address))
}

pub fn inspect_mode(file: &mut (impl Read + Seek), size: u64, display: &str, mode: super::NativeMode) -> Result<String, String> {
    let code_address = mode.address();
    let mut header = [0u8; 32];
    read(file, size, 0, &mut header[..28])?;
    let (little, is_64) = match &header[..4] {
        [0xce,0xfa,0xed,0xfe] => (true,false), [0xcf,0xfa,0xed,0xfe] => (true,true),
        [0xfe,0xed,0xfa,0xce] => (false,false), [0xfe,0xed,0xfa,0xcf] => (false,true),
        _ => return Err("Invalid Mach-O magic".into()),
    };
    let header_size = if is_64 { 32u64 } else { 28 };
    if is_64 { read(file, size, 28, &mut header[28..])?; }
    let cpu = u32at(&header, 4, little);
    let commands = u32at(&header, 16, little);
    let command_bytes = u32at(&header, 20, little);
    let end = header_size.checked_add(u64::from(command_bytes)).ok_or("Mach-O command offset overflow")?;
    if end > size { return Err("Mach-O load commands exceed file bounds".into()); }
    let mut segments = Vec::new();
    let mut text_segments = Vec::new();
    let mut libraries = Vec::new();
    let mut runpaths = Vec::new();
    let mut entry = None;
    let mut encrypted = None;
    let mut symbol_table = None;
    let mut offset = header_size;
    for _ in 0..commands.min(256) {
        let mut command = [0u8; 72];
        if offset.checked_add(8).is_none_or(|v| v > end) { return Err("Truncated Mach-O load command".into()); }
        read(file, size, offset, &mut command[..8])?;
        let kind = u32at(&command, 0, little);
        let length = u32at(&command, 4, little) as u64;
        if length < 8 || length % (if is_64 { 8 } else { 4 }) != 0 || offset.checked_add(length).is_none_or(|v| v > end) { return Err("Invalid Mach-O load command size".into()); }
        if kind == 1 || kind == 0x19 {
            let wide = kind == 0x19;
            let needed = if wide { 72 } else { 56 };
            if length < needed { return Err("Truncated Mach-O segment".into()); }
            read(file, size, offset, &mut command[..needed as usize])?;
            let name_end = command[8..24].iter().position(|&c| c == 0).unwrap_or(16);
            let name = String::from_utf8_lossy(&command[8..8 + name_end]).into_owned();
            let (address, virtual_size, file_offset, file_size, prot) = if wide {
                (u64at(&command,24,little),u64at(&command,32,little),u64at(&command,40,little),u64at(&command,48,little),u32at(&command,60,little))
            } else {
                (u64::from(u32at(&command,24,little)),u64::from(u32at(&command,28,little)),u64::from(u32at(&command,32,little)),u64::from(u32at(&command,36,little)),u32at(&command,44,little))
            };
            if name == "__TEXT" { text_segments.push((address,virtual_size,file_offset,file_size,prot)); }
            if !mode.dependencies_only() {
                segments.push(json!({"name":name,"virtual_address":address,"virtual_size":virtual_size,"file_offset":file_offset,"file_size":file_size,
                    "file_range_valid":file_offset.checked_add(file_size).is_some_and(|v| v <= size),"readable":prot & 1 != 0,"writable":prot & 2 != 0,"executable":prot & 4 != 0}));
            }
        } else if matches!(kind, 0xc | 0x80000018 | 0x8000001f | 0x80000023 | 0x20 | 0x8000001c) {
            let minimum = if kind == 0x8000001c { 12 } else { 24 };
            if length < minimum { return Err("Truncated Mach-O path command".into()); }
            read(file, size, offset, &mut command[..minimum as usize])?;
            let name_offset = u32at(&command, 8, little) as u64;
            if name_offset < minimum || name_offset >= length { return Err("Invalid Mach-O library name offset".into()); }
            let mut name = vec![0; (length - name_offset).min(1024) as usize];
            read(file, size, offset + name_offset, &mut name)?;
            let end = name.iter().position(|&b| b == 0).ok_or("Unterminated or oversized Mach-O library name")?;
            let path = std::str::from_utf8(&name[..end]).map_err(|_| "Invalid Mach-O library name")?;
            if kind == 0x8000001c {
                runpaths.push(path.to_owned());
            } else {
                libraries.push(json!({"path":path,"weak":kind == 0x80000018,"reexport":kind == 0x8000001f,"upward":kind == 0x80000023}));
            }
        } else if kind == 2 {
            if length < 24 { return Err("Truncated Mach-O symbol table command".into()); }
            if symbol_table.is_some() { return Err("Duplicate Mach-O symbol table commands".into()); }
            read(file, size, offset, &mut command[..24])?;
            symbol_table = Some([u32at(&command,8,little),u32at(&command,12,little),u32at(&command,16,little),u32at(&command,20,little)]);
        } else if kind == 0x80000028 {
            if length < 24 { return Err("Truncated Mach-O entry command".into()); }
            if entry.is_some() { return Err("Duplicate Mach-O entry commands".into()); }
            read(file, size, offset, &mut command[..24])?;
            entry = Some(u64at(&command, 8, little));
        } else if kind == 0x21 || kind == 0x2c {
            if length < 20 { return Err("Truncated Mach-O encryption command".into()); }
            read(file, size, offset, &mut command[..20])?;
            encrypted = Some(encrypted.unwrap_or(false) || u32at(&command,16,little) != 0);
        }
        offset += length;
    }
    if commands <= 256 && offset != end { return Err("Mach-O command count and size disagree".into()); }
    let mut value: Value = json!({"path":display,"format":"Mach-O","size_bytes":size,"bits":if is_64 {64} else {32},"endianness":if little {"little"} else {"big"},
        "machine":match cpu { 7=>"x86",0x01000007=>"x86_64",12=>"ARM",0x0100000c=>"ARM64",_=>"unknown" },
        "file_type":u32at(&header,12,little),"load_command_count":commands,"truncated":commands>256,"segments":segments,"libraries":libraries,"runpaths":runpaths,
        "entry_file_offset":entry,"encrypted":encrypted,"limitations":"Static headers, bounded symbols and entry-point instructions where supported; signatures and code semantics are not validated."});
    if mode.dependencies_only() {
        value["segments"] = Value::Null;
        return Ok(value.to_string());
    }
    if let Some(spec) = symbol_table {
        match symbols(file, size, spec, is_64, little) {
            Ok(data) => value["symbols"] = data,
            Err(error) => value["symbols_error"] = json!(error),
        }
    }
    if entry.is_some() || code_address.is_some() {
        let decode = (|| -> Result<Value, String> {
            if !little || !matches!((cpu,is_64), (7,false) | (0x01000007,true) | (0x0100000c,true)) {
                return Err("Unsupported Mach-O architecture or byte order".into());
            }
            if commands > 256 { return Err("Load command limit prevents reliable address mapping".into()); }
            if encrypted == Some(true) { return Err("Mach-O reports encrypted content".into()); }
            if text_segments.len() != 1 { return Err("Mach-O must have one __TEXT segment for entry decoding".into()); }
            let (address, virtual_size, file_offset, file_size, prot) = text_segments[0];
            if prot & 4 == 0 { return Err("Mach-O __TEXT segment is not executable".into()); }
            let relative = match code_address {
                Some(target) => target.checked_sub(address).ok_or("Target precedes __TEXT")?,
                None => entry.ok_or("Missing Mach-O entry")?,
            };
            if relative >= file_size || relative >= virtual_size { return Err("Mach-O address is outside __TEXT".into()); }
            let position = file_offset.checked_add(relative).ok_or("Mach-O entry offset overflow")?;
            let ip = address.checked_add(relative).ok_or("Mach-O entry address overflow")?;
            if position >= size { return Err("Mach-O entry exceeds file bounds".into()); }
            let count = (file_size-relative).min(virtual_size-relative).min(size-position).min(256);
            let mut bytes = vec![0; count as usize];
            read(file,size,position,&mut bytes)?;
            Ok(super::trace::inspect(&bytes, ip, |data, address| if cpu == 0x0100000c { super::arm64::disassemble(data, address) } else { super::x86::disassemble(data, if is_64 {64} else {32}, address) }, |target| {
                let delta = target.checked_sub(address).ok_or("Target precedes __TEXT")?;
                if delta >= file_size || delta >= virtual_size { return Err("Target is outside __TEXT".into()); }
                let position = file_offset.checked_add(delta).ok_or("Mach-O target overflow")?;
                if position >= size { return Err("Mach-O target exceeds file bounds".into()); }
                let mut data = vec![0; (file_size-delta).min(virtual_size-delta).min(size-position).min(256) as usize];
                read(file,size,position,&mut data)?;
                Ok(data)
            }))
        })();
        let (field, error) = if code_address.is_some() {
            ("code_disassembly", "code_disassembly_error")
        } else {
            ("entry_disassembly", "entry_disassembly_error")
        };
        match decode {
            Ok(data) => value[field] = data,
            Err(reason) => value[error] = json!(reason),
        }
    }
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_arm64_segments_libraries_and_entry() {
        let mut bytes = vec![0u8; 168];
        bytes[..4].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);
        for (at, n) in [(4,0x0100000cu32),(12,2),(16,3),(20,136),(32,0x19),(36,72),
            (92,5),(104,0xc),(108,40),(112,24),(144,0x80000028),(148,24)] {
            bytes[at..at+4].copy_from_slice(&n.to_le_bytes());
        }
        bytes[40..46].copy_from_slice(b"__TEXT");
        bytes[56..64].copy_from_slice(&0x100000000u64.to_le_bytes());
        bytes[64..72].copy_from_slice(&168u64.to_le_bytes());
        bytes[80..88].copy_from_slice(&168u64.to_le_bytes());
        bytes[128..139].copy_from_slice(b"/usr/lib/x\0");
        bytes[152..160].copy_from_slice(&128u64.to_le_bytes());
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap()).unwrap();
        assert_eq!(result["machine"], "ARM64");
        assert_eq!(result["segments"][0]["name"], "__TEXT");
        assert_eq!(result["segments"][0]["executable"], true);
        assert_eq!(result["libraries"][0]["path"], "/usr/lib/x");
        assert_eq!(result["entry_file_offset"], 128);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app investiga las bibliotecas").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        crate::rea::dependencies::check_chat(project.path(), "app", "/usr/lib/x");
        assert!(ok && output.contains("Mach-O") && output.contains("/usr/lib/x"), "{output}");
        assert!(inspect(&mut Cursor::new(&bytes), 167, "app").is_err());
        bytes[108..112].copy_from_slice(&4u32.to_le_bytes());
        assert!(inspect(&mut Cursor::new(&bytes), bytes.len() as u64, "app").is_err());
    }

    #[test]
    fn reads_big_endian_32_bit_header() {
        let mut bytes = [0u8; 28];
        bytes[..4].copy_from_slice(&[0xfe,0xed,0xfa,0xce]);
        bytes[4..8].copy_from_slice(&7u32.to_be_bytes());
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes), 28, "old").unwrap()).unwrap();
        assert_eq!(result["machine"], "x86");
        assert_eq!(result["endianness"], "big");
        assert_eq!(result["bits"], 32);
    }

    #[test]
    fn disassembles_x86_entry_only_in_executable_text() {
        let mut bytes = vec![0u8; 192];
        bytes[..4].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);
        for (at, value) in [(4,0x01000007u32),(12,2),(16,2),(20,96),(32,0x19),(36,72),(92,5),(104,0x80000028),(108,24)] {
            bytes[at..at+4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[40..46].copy_from_slice(b"__TEXT");
        bytes[56..64].copy_from_slice(&0x100000000u64.to_le_bytes());
        bytes[64..72].copy_from_slice(&192u64.to_le_bytes());
        bytes[80..88].copy_from_slice(&192u64.to_le_bytes());
        bytes[112..120].copy_from_slice(&128u64.to_le_bytes());
        bytes[128..133].copy_from_slice(&[0x55,0x48,0x89,0xe5,0xc3]);
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes),bytes.len() as u64,"app").unwrap()).unwrap();
        assert_eq!(result["entry_disassembly"]["instructions"][0]["instruction"], "push rbp");
        assert_eq!(result["entry_disassembly"]["start_address"], 0x100000080u64);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app analiza el inicio").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok && output.contains("push rbp"), "{output}");
        let preview = super::super::method_view::preview("inspect_binary", &output).unwrap();
        assert!(preview.kind == crate::rea::method_view::PreviewKind::Assembly && preview.text.contains("push rbp"));
        let target = 0x100000081u64;
        let tool = json!({"name":"inspect_binary","arguments":{"path":"/workspace/app","code_address":target}});
        let parsed = crate::actions::parse_reply(&format!("<programming-with-anything-tool>{tool}</programming-with-anything-tool>"));
        let (ok, output) = crate::flow::run_step(project.path(), &parsed.actions[0]);
        assert!(ok && output.contains("code_disassembly") && output.contains(&target.to_string()), "{output}");
        for invalid in [1, 0x1000000c0] {
            let output = inspect_at(&mut Cursor::new(&bytes), 192, "app", Some(invalid)).unwrap();
            assert!(output.contains("code_disassembly_error"));
        }
        bytes[4..8].copy_from_slice(&0x0100000cu32.to_le_bytes());
        bytes[128..136].copy_from_slice(&[0x1f,0x20,0x03,0xd5,0xc0,0x03,0x5f,0xd6]);
        let arm: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes),bytes.len() as u64,"app").unwrap()).unwrap();
        assert_eq!(arm["entry_disassembly"]["architecture"], "ARM64");
        assert_eq!(arm["entry_disassembly"]["stop_reason"], "control_flow_boundary");
        bytes[128..132].copy_from_slice(&0xd2800540u32.to_le_bytes());
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        assert!(ok, "{output}");
        let preview = super::super::method_view::preview("inspect_binary", &output).unwrap();
        assert!(preview.kind == crate::rea::method_view::PreviewKind::Assembly && preview.title.contains("ARM64") && preview.text.contains("ret"));
        assert_eq!(preview.register_code.as_deref(), Some("x0 = 0x2a;\nreturn;"));
        bytes[92..96].copy_from_slice(&1u32.to_le_bytes());
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes),bytes.len() as u64,"app").unwrap()).unwrap();
        assert!(result["entry_disassembly_error"].as_str().unwrap().contains("not executable"));
    }

    #[test]
    fn reads_symbols_and_reports_invalid_names_and_tables() {
        let mut bytes = vec![0u8; 104];
        bytes[..4].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);
        for (at, value) in [(4,0x0100000cu32),(16,1),(20,24),(32,2),(36,24),(40,56),(44,2),(48,88),(52,16),(56,1),(72,99)] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[60] = 0x0f;
        bytes[61] = 1;
        bytes[64..72].copy_from_slice(&0x100000123u64.to_le_bytes());
        bytes[89..96].copy_from_slice(b"_start\0");
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap()).unwrap();
        assert_eq!(result["symbols"]["entries"][0]["name"], "_start");
        assert_eq!(result["symbols"]["entries"][0]["value"], 0x100000123u64);
        assert_eq!(result["symbols"]["entries"][0]["external"], true);
        assert_eq!(result["symbols"]["entries"][1]["name_error"], "String index out of bounds");
        bytes[44..48].copy_from_slice(&u32::MAX.to_le_bytes());
        let result: Value = serde_json::from_str(&inspect(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap()).unwrap();
        assert!(result["symbols_error"].as_str().unwrap().contains("bounds"));
    }

    #[test]
    fn inspects_universal_slices_and_rejects_overlap() {
        let mut bytes = vec![0u8; 160];
        bytes[..4].copy_from_slice(&[0xca,0xfe,0xba,0xbe]);
        for (at, n) in [(4,2u32),(8,0x01000007),(16,64),(20,32),(24,5),(28,0x0100000c),(36,128),(40,32),(44,5)] {
            bytes[at..at + 4].copy_from_slice(&n.to_be_bytes());
        }
        for (at, cpu) in [(64,0x01000007u32),(128,0x0100000cu32)] {
            bytes[at..at + 4].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);
            bytes[at + 4..at + 8].copy_from_slice(&cpu.to_le_bytes());
        }
        let result: Value = serde_json::from_str(&inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap()).unwrap();
        assert_eq!(result["slices"][0]["analysis"]["machine"], "x86_64");
        assert_eq!(result["slices"][1]["analysis"]["machine"], "ARM64");
        assert_eq!(result["slices"][1]["cpu_matches_header"], true);
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("app"), &bytes).unwrap();
        let action = crate::actions::rea_initial_action("@rea /workspace/app identifica arquitecturas").unwrap();
        let (ok, output) = crate::flow::run_step(project.path(), &action);
        crate::rea::dependencies::check_chat(project.path(), "app", "ARM64");
        assert!(ok && output.contains("Universal Mach-O") && output.contains("ARM64"), "{output}");
        let card = crate::rea::method_view::preview("inspect_binary", &output).unwrap();
        assert!(!card.partial && card.text.contains("ARM64") && card.text.contains("x86_64"));
        bytes[28..32].copy_from_slice(&0x01000007u32.to_be_bytes());
        let mismatch = inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap();
        let card = crate::rea::method_view::preview("inspect_binary", &mismatch).unwrap();
        assert!(card.partial && card.text.contains("× CPU · #2"));
        bytes[36..40].copy_from_slice(&64u32.to_be_bytes());
        assert!(inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap_err().contains("Overlapping"));
        bytes[36..40].copy_from_slice(&160u32.to_be_bytes());
        assert!(inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap_err().contains("bounds"));
    }

    #[test]
    fn inspects_64_bit_universal_table() {
        let mut bytes = vec![0u8; 96];
        bytes[..4].copy_from_slice(&[0xca,0xfe,0xba,0xbf]);
        bytes[4..8].copy_from_slice(&1u32.to_be_bytes());
        bytes[8..12].copy_from_slice(&0x0100000cu32.to_be_bytes());
        bytes[16..24].copy_from_slice(&64u64.to_be_bytes());
        bytes[24..32].copy_from_slice(&32u64.to_be_bytes());
        bytes[32..36].copy_from_slice(&5u32.to_be_bytes());
        bytes[64..68].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);
        bytes[68..72].copy_from_slice(&0x0100000cu32.to_le_bytes());
        let result: Value = serde_json::from_str(&inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").unwrap()).unwrap();
        assert_eq!(result["slices"][0]["analysis"]["machine"], "ARM64");
        bytes[16..24].copy_from_slice(&u64::MAX.to_be_bytes());
        assert!(inspect_universal(&mut Cursor::new(&bytes), bytes.len() as u64, "app").is_err());
    }
}

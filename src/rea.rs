//! Bounded static binary inspection based on REA's target detection.
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

// REA src/domain/binaryContainer.ts and src/domain/dosMz.ts, MIT, morluto.
fn has_elf_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
}
fn has_dos_mz_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MZ")
}

fn u16le(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub fn inspect(path: &Path, display: &str) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot open {display}: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("The target must be a regular file.".into());
    }
    let mut header = [0u8; 64];
    let n = file.read(&mut header).map_err(|e| e.to_string())?;
    let b = &header[..n];
    let mut facts = json!({"path": display, "size_bytes": metadata.len(), "analysis": "static headers only", "based_on": "REA (morluto/rea), MIT"});
    if has_elf_magic(b) {
        facts["format"] = json!("ELF");
        facts["bits"] = match b.get(4) {
            Some(1) => json!(32),
            Some(2) => json!(64),
            _ => Value::Null,
        };
        facts["endianness"] = match b.get(5) {
            Some(1) => json!("little"),
            Some(2) => json!("big"),
            _ => Value::Null,
        };
        if n >= 20 {
            let machine = match b[5] {
                1 => u16::from_le_bytes([b[18], b[19]]),
                2 => u16::from_be_bytes([b[18], b[19]]),
                _ => 0,
            };
            facts["machine"] = json!(match machine {
                3 => "x86",
                62 => "x86_64",
                40 => "ARM",
                183 => "ARM64",
                243 => "RISC-V",
                _ => "unknown",
            });
        }
    } else if has_dos_mz_magic(b) {
        facts["format"] = json!("DOS MZ");
        if let Some(offset) =
            u32le(b, 0x3c).filter(|&o| u64::from(o) + 24 <= metadata.len() && o <= 16 * 1024 * 1024)
        {
            let mut pe = [0u8; 24];
            if file.seek(SeekFrom::Start(u64::from(offset))).is_ok()
                && file.read_exact(&mut pe).is_ok()
                && pe.starts_with(b"PE\0\0")
            {
                facts["format"] = json!("PE");
                facts["machine"] = json!(match u16le(&pe, 4).unwrap_or(0) {
                    0x14c => "x86",
                    0x8664 => "x86_64",
                    0xaa64 => "ARM64",
                    0x1c4 => "ARM",
                    _ => "unknown",
                });
                facts["sections"] = json!(u16le(&pe, 6));
            }
        }
    } else if b.starts_with(b"\0asm\x01\0\0\0") {
        facts["format"] = json!("WebAssembly");
    } else {
        facts["format"] = json!("unknown");
    }
    serde_json::to_string_pretty(&facts).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_rea_magic_detection_cases() {
        let cases: &[(&[u8], bool, bool)] = &[
            (&[], false, false),
            (b"M", false, false),
            (b"MZ", false, true),
            (b"\x7fEL", false, false),
            (b"\x7fELF", true, false),
            (b"\x7fELF\0", true, false),
            (b"MZ\0", false, true),
            (b"\0asm", false, false),
        ];
        for &(bytes, elf, mz) in cases {
            assert_eq!((has_elf_magic(bytes), has_dos_mz_magic(bytes)), (elf, mz));
        }
    }
    #[test]
    fn identifies_elf_and_truncated_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a");
        let mut b = [0u8; 20];
        b[..4].copy_from_slice(b"\x7fELF");
        b[4] = 2;
        b[5] = 1;
        b[18] = 62;
        std::fs::write(&p, b).unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a").unwrap()).unwrap();
        assert_eq!(v["format"], "ELF");
        assert_eq!(v["machine"], "x86_64");
        std::fs::write(&p, b"\x7fEL").unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a").unwrap()).unwrap();
        assert_eq!(v["format"], "unknown");
    }
    #[test]
    fn identifies_pe_without_reading_the_whole_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.exe");
        let mut b = vec![0u8; 152];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c] = 128;
        b[128..132].copy_from_slice(b"PE\0\0");
        b[132..134].copy_from_slice(&0x8664u16.to_le_bytes());
        b[134..136].copy_from_slice(&3u16.to_le_bytes());
        std::fs::write(&p, b).unwrap();
        let v: Value = serde_json::from_str(&inspect(&p, "/workspace/a.exe").unwrap()).unwrap();
        assert_eq!(v["format"], "PE");
        assert_eq!(v["machine"], "x86_64");
        assert_eq!(v["sections"], 3);
    }

    #[test]
    fn identifies_webassembly_and_dos_headers() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("program");
        for (bytes, format) in [
            (&b"\0asm\x01\0\0\0"[..], "WebAssembly"),
            (&b"MZ"[..], "DOS MZ"),
        ] {
            std::fs::write(&p, bytes).unwrap();
            let value: Value =
                serde_json::from_str(&inspect(&p, "/workspace/program").unwrap()).unwrap();
            assert_eq!(value["format"], format);
        }
    }
    #[cfg(windows)]
    #[test]
    fn identifies_a_real_windows_executable() {
        let exe = std::env::current_exe().unwrap();
        let v: Value =
            serde_json::from_str(&inspect(&exe, "/workspace/test.exe").unwrap()).unwrap();
        assert_eq!(v["format"], "PE");
        assert_eq!(v["machine"], "x86_64");
    }
}

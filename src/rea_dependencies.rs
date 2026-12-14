use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct Native {
    #[serde(default)]
    format: String,
    machine: Option<String>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    slices: Vec<Slice>,
    architecture_count: Option<usize>,
    pe_details: Option<Pe>,
    elf_details: Option<Elf>,
    pe_details_error: Option<String>,
    elf_details_error: Option<String>,
}

#[derive(Deserialize)]
struct Library {
    path: String,
}

#[derive(Deserialize)]
struct Slice {
    analysis: Option<Native>,
    analysis_error: Option<String>,
    cpu_matches_header: Option<bool>,
}

#[derive(Deserialize)]
struct Pe {
    imports: Option<Imports>,
    imports_error: Option<String>,
    version_info: Option<Value>,
}

#[derive(Deserialize)]
struct Imports {
    libraries: Vec<Dll>,
    truncated: bool,
}

#[derive(Deserialize)]
struct Dll {
    library: String,
}

#[derive(Deserialize)]
struct Elf {
    dependencies: Option<Needed>,
    dependencies_error: Option<String>,
}

#[derive(Deserialize)]
struct Needed {
    libraries: Vec<String>,
    truncated: bool,
}

pub(crate) fn summarize(content: &str, path: &str) -> Result<String, String> {
    let report: Native = serde_json::from_str(content).map_err(|e| e.to_string())?;
    let mut groups = Vec::new();
    let mut partial = report.truncated
        || (report.format == "Universal Mach-O"
            && (report.slices.is_empty()
                || report.architecture_count != Some(report.slices.len())));
    let mut version = None;
    let mut group =
        |machine: Option<String>, names: Vec<String>, truncated: bool, error: Option<String>| {
            partial |= truncated || error.is_some() || names.len() > 64;
            let mut libraries = Vec::new();
            for name in names.into_iter().take(64) {
                if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
                    partial = true;
                    continue;
                }
                libraries.push(name);
            }
            groups.push(json!({"machine":machine,"libraries":libraries,"error":error}));
        };
    match report.format.as_str() {
        "PE" => {
            let pe = report.pe_details.ok_or_else(|| {
                report
                    .pe_details_error
                    .unwrap_or_else(|| "Missing PE details".into())
            })?;
            version = pe.version_info;
            let imports = pe.imports.ok_or_else(|| {
                pe.imports_error
                    .unwrap_or_else(|| "PE import directory unavailable".into())
            })?;
            group(
                report.machine,
                imports
                    .libraries
                    .into_iter()
                    .map(|dll| dll.library)
                    .collect(),
                imports.truncated,
                None,
            );
        }
        "ELF" => {
            let elf = report.elf_details.ok_or_else(|| {
                report
                    .elf_details_error
                    .unwrap_or_else(|| "Missing ELF details".into())
            })?;
            let needed = elf.dependencies.ok_or_else(|| {
                elf.dependencies_error
                    .unwrap_or_else(|| "ELF dependencies unavailable".into())
            })?;
            group(report.machine, needed.libraries, needed.truncated, None);
        }
        "Mach-O" => group(
            report.machine,
            report.libraries.into_iter().map(|lib| lib.path).collect(),
            report.truncated,
            None,
        ),
        "Universal Mach-O" => {
            for slice in report.slices {
                if let Some(info) = slice.analysis {
                    group(
                        info.machine,
                        info.libraries.into_iter().map(|lib| lib.path).collect(),
                        info.truncated,
                        (slice.cpu_matches_header == Some(false))
                            .then(|| "CPU mismatch".to_owned()),
                    );
                } else {
                    group(None, Vec::new(), true, slice.analysis_error);
                }
            }
        }
        _ => return Err("Dependencies require PE, ELF or Mach-O".into()),
    }
    Ok(json!({"format":"Native dependencies","binary_format":report.format,"path":path,
        "groups":groups,"version_info":version,"partial":partial,
        "scope":"Declared standard PE imports, ELF DT_NEEDED or Mach-O library commands only. Runtime loading is unverified."}).to_string())
}

#[cfg(test)]
pub(crate) fn check_chat(root: &std::path::Path, file: &str, expected: &str) {
    let draft = format!("@rea \"/workspace/{file}\"");
    assert_eq!(crate::actions::rea_shortcuts(&draft), &["/dependencies"]);
    let request = format!("{draft} /dependencies");
    assert_eq!(
        crate::actions::rea_command_target(&request),
        Some(draft.as_str())
    );
    let display = format!("/workspace/{file}");
    let path = root.join(file);
    let full = super::inspect(&path, &display).unwrap();
    let focused = super::inspect_with_options(
        &path,
        &display,
        None,
        &[],
        &[],
        super::NativeMode::Dependencies,
        None,
    )
    .unwrap();
    for key in ["entry_disassembly", "symbol_tables", "symbols", "exports"] {
        assert!(!focused.contains(&format!("\"{key}\"")), "{key}");
    }
    assert_eq!(
        summarize(&full, &display).unwrap(),
        summarize(&focused, &display).unwrap()
    );
    if file.ends_with(".exe") {
        println!(
            "PE report bytes: full={} dependencies={}",
            full.len(),
            focused.len()
        );
        assert!(focused.len() < full.len());
        let wrapped = crate::actions::format_result("inspect_binary", &full);
        let original = crate::actions::format_result("read", &full).len() + "inspect_binary".len()
            - "read".len();
        let (name, compact) = crate::flow::stored_result(&wrapped).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&full).unwrap(),
            serde_json::from_str::<Value>(&compact).unwrap()
        );
        let before = super::method_view::preview(&name, &full).unwrap();
        let after = super::method_view::preview(&name, &compact).unwrap();
        assert_eq!((before.title, before.text), (after.title, after.text));
        assert!(wrapped.len() < original);
        println!(
            "PE result block bytes: original={original} compact={}",
            wrapped.len()
        );
    }
    let action = crate::actions::rea_initial_action(&request).unwrap();
    let (ok, output) = crate::flow::run_step(root, &action);
    assert!(ok, "{output}");
    assert!(!output.contains("entry_disassembly"));
    let preview = super::method_view::preview("inspect_binary", &output).unwrap();
    assert!(preview.text.contains(expected), "{output}");
}

#[cfg(windows)]
#[test]
fn windows_dependencies_from_real_test_binary() {
    let file = std::env::current_exe().unwrap();
    check_chat(
        file.parent().unwrap(),
        file.file_name().unwrap().to_str().unwrap(),
        "Programming with anything",
    );
}

#[test]
fn missing_dependencies_are_not_an_empty_list() {
    let error = summarize(
        r#"{"format":"ELF","elf_details":{"dependencies_error":"invalid table"}}"#,
        "test",
    )
    .unwrap_err();
    assert_eq!(error, "invalid table");
    let empty = summarize(
        r#"{"format":"ELF","elf_details":{"dependencies":{"libraries":[],"truncated":false}}}"#,
        "test",
    )
    .unwrap();
    let value: Value = serde_json::from_str(&empty).unwrap();
    assert_eq!(value["groups"][0]["libraries"], json!([]));
    assert_eq!(value["partial"], false);
}

#[test]
fn universal_dependencies_preserve_incomplete_architecture_coverage() {
    let mut source = json!({"format":"Universal Mach-O","architecture_count":2,"slices":[
        {"analysis":{"format":"Mach-O","machine":"ARM64","libraries":[{"path":"libA"}]}},
        {"analysis":{"format":"Mach-O","machine":"x86_64","libraries":[{"path":"libB"}]}}
    ]});
    let inspect = |source: &Value| -> Value {
        serde_json::from_str(&summarize(&source.to_string(), "/workspace/app").unwrap()).unwrap()
    };
    assert_eq!(inspect(&source)["partial"], false);
    source["architecture_count"] = json!(3);
    let partial = inspect(&source);
    assert_eq!(partial["partial"], true);
    assert_eq!(partial["groups"][1]["libraries"], json!(["libB"]));
    source["slices"] = json!([]);
    assert_eq!(inspect(&source)["partial"], true);
}

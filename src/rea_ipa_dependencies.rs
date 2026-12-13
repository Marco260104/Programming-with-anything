use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Inventory<'a> {
    entries: HashMap<&'a str, bool>,
}

fn local_path(base: &str, path: &str) -> Option<String> {
    let relative = path
        .strip_prefix("@executable_path/")
        .or_else(|| path.strip_prefix("@loader_path/"))?;
    let mut parts: Vec<_> = base.split('/').collect();
    for part in relative.split('/') {
        match part {
            "." | "" => {}
            ".." if parts.len() > 2 => {
                parts.pop();
            }
            ".." => return None,
            item => parts.push(item),
        }
    }
    Some(parts.join("/"))
}

impl<'a> Inventory<'a> {
    pub(super) fn record(&mut self, name: &'a str) {
        if name.len() <= 512
            && !name.ends_with('/')
            && !name.contains('\\')
            && !name.chars().any(char::is_control)
        {
            self.entries
                .entry(name)
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
    }

    pub(super) fn annotate(&self, executable: &str, binary: &mut Value) {
        let Some((base, _)) = executable.rsplit_once('/') else {
            return;
        };
        if let Some(slices) = binary.get_mut("slices").and_then(Value::as_array_mut) {
            for slice in slices {
                if let Some(info) = slice.get_mut("analysis") {
                    self.link(base, info);
                }
            }
        } else {
            self.link(base, binary);
        }
    }

    fn link(&self, base: &str, info: &mut Value) {
        let roots: Vec<String> = info["runpaths"]
            .as_array()
            .into_iter()
            .flatten()
            .take(16)
            .filter_map(|v| local_path(base, v.as_str()?))
            .collect();
        let partial = info["runpaths"].as_array().is_some_and(|v| v.len() > 16)
            || info["libraries"].as_array().is_some_and(|v| v.len() > 64);
        info["dependency_scan_partial"] = json!(partial);
        for library in info["libraries"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .take(64)
        {
            let Some(path) = library["path"].as_str() else {
                continue;
            };
            let mut matches = Vec::new();
            let mut duplicate = false;
            let mut check = |candidate: String| match self.entries.get(candidate.as_str()) {
                Some(true) if !matches.contains(&candidate) => matches.push(candidate),
                Some(false) => duplicate = true,
                _ => {}
            };
            if let Some(tail) = path.strip_prefix("@rpath/") {
                if tail.split('/').any(|part| matches!(part, "" | ".." | ".")) {
                    continue;
                }
                for root in &roots {
                    check(format!("{root}/{tail}"));
                }
            } else if let Some(candidate) = local_path(base, path) {
                check(candidate);
            } else {
                continue;
            }
            if duplicate {
                library["duplicate_archive_path"] = json!(true);
            }
            if matches.len() > 4 {
                library["candidates_truncated"] = json!(true);
            }
            matches.truncate(4);
            library["archive_candidates"] = json!(matches);
        }
    }
}

#[test]
fn resolves_only_unique_archive_entries_inside_the_host() {
    let mut inventory = Inventory::default();
    let local = "Payload/Notes.app/Frameworks/Shared.framework/Shared";
    let repeated = "Payload/Notes.app/Frameworks/duplicate.dylib";
    for path in [local, repeated, repeated, "Payload/Other.app/Library"] {
        inventory.record(path);
    }
    let mut binary = json!({"runpaths":["@executable_path/../../Frameworks"], "libraries":[
        {"path":"@rpath/Shared.framework/Shared"}, {"path":"@rpath/duplicate.dylib"},
        {"path":"@loader_path/../../../Other.app/Library"}, {"path":"/usr/lib/system.dylib"}
    ]});
    inventory.annotate("Payload/Notes.app/PlugIns/Share.appex/Share", &mut binary);
    let libs = &binary["libraries"];
    assert_eq!(libs[0]["archive_candidates"], json!([local]));
    assert_eq!(libs[1]["duplicate_archive_path"], true);
    assert_eq!(libs[1]["archive_candidates"], json!([]));
    assert!(libs[2]["archive_candidates"].is_null());
    assert!(libs[3]["archive_candidates"].is_null());
}

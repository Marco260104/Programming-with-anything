use serde_json::{Value, json};
use std::collections::BTreeMap;

fn signature(identity: &Value) -> Option<String> {
    let prototype = &identity["prototype"];
    let owner = identity["class"].as_str()?;
    let name = identity["name"].as_str()?;
    let args = prototype["parameters"].as_array()?;
    let result = prototype["return_type"].as_str()?;
    serde_json::to_string(&(owner, name, args, result)).ok()
}

pub(super) fn link(mut reports: Vec<(&str, &mut Value)>) {
    let mut definitions = BTreeMap::new();
    for (dex, (_, code)) in reports.iter().enumerate() {
        for (slot, method) in code["methods"].as_array().into_iter().flatten().enumerate() {
            if let Some(key) = signature(&method["identity"]) {
                definitions
                    .entry(key)
                    .or_insert_with(Vec::new)
                    .push((dex, slot));
            }
        }
    }
    let mut links = Vec::new();
    for (dex, (_, code)) in reports.iter().enumerate() {
        for (slot, reference) in code["references"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if reference["kind"] != "method" {
                continue;
            }
            let Some(key) = signature(&reference["target"]) else {
                continue;
            };
            let Some(matches) = definitions.get(&key) else {
                continue;
            };
            if let [(target, method)] = matches.as_slice() {
                links.push((dex, slot, *target, *method));
            }
        }
    }
    for (dex, slot, target, method) in links {
        let reference = &reports[dex].1["references"][slot];
        let caller = json!({"dex": reports[dex].0, "method_index":reference["caller_method_index"],
            "offset_code_units":reference["offset_code_units"]});
        let definition = &reports[target].1["methods"][method];
        let location = json!({"dex":reports[target].0, "method_index":definition["method_index"],
            "has_code":!definition["code"].is_null()});
        reports[dex].1["references"][slot]["declared_method"] = location;
        let incoming = &mut reports[target].1["methods"][method]["declared_callers"];
        if incoming.is_null() {
            *incoming = json!([]);
        }
        if let Some(list) = incoming.as_array_mut() {
            list.push(caller);
        }
    }
}

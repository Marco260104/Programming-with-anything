use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
pub struct Preview {
    pub title: String,
    pub text: String,
    pub pseudo: bool,
    pub partial: bool,
}

pub fn preview(name: &str, content: &str) -> Option<Preview> {
    if name != "inspect_binary"
        || content.len() > 512 * 1024
        || !content.contains("\"dex_method_index\"")
    {
        return None;
    }
    let report: Value = serde_json::from_str(content).ok()?;
    let index = report["dex_method_index"].as_u64()?;
    let [method] = report["code"]["methods"].as_array()?.as_slice() else {
        return None;
    };
    if method["method_index"].as_u64()? != index {
        return None;
    }
    let dex = report["dex"].as_str()?.rsplit('/').next()?;
    let title = format!("{} · {} · #{index}", method["name"].as_str()?, dex)
        .chars()
        .filter(|c| !c.is_control())
        .take(144)
        .collect();
    let body = &method["code"];
    let pseudo = body["complete"] == true && body["pseudocode"].is_array();
    let mut partial = body["decoded_all"] != true;
    let rows = body[if pseudo { "pseudocode" } else { "instructions" }].as_array()?;
    let mut text = String::new();
    for row in rows {
        let line = if pseudo {
            row.as_str()?.to_owned()
        } else {
            let offset = row["offset_code_units"].as_u64()?;
            let instruction = row["instruction"]
                .as_str()
                .or_else(|| row["status"].as_str())?;
            format!("{offset:04x}  {instruction}")
        };
        if text.len() + line.len() + 1 > 8192 {
            partial = true;
            text.push('…');
            break;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
    }
    if text.is_empty() {
        return None;
    }
    Some(Preview {
        title,
        text,
        pseudo,
        partial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn falls_back_to_partial_instructions_and_rejects_mismatched_reports() {
        let mut report = json!({"dex":"classes.dex","dex_method_index":4,"code":{"methods":[
            {"method_index":4,"name":"save","code":{"complete":false,"decoded_all":false,
             "pseudocode":["unreliable"],"instructions":[{"offset_code_units":10,"instruction":"return v0"}]}}
        ]}});
        let view = preview("inspect_binary", &report.to_string()).unwrap();
        assert!(!view.pseudo && view.partial);
        assert_eq!(view.text, "000a  return v0");
        report["dex_method_index"] = json!(3);
        assert!(preview("inspect_binary", &report.to_string()).is_none());
    }
}

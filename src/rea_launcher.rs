use serde_json::{json, Map, Value};

#[derive(Default)]
pub(super) struct Launchers {
    stack: Vec<(u32, &'static str)>,
    package: String,
    component: Option<(String, String)>,
    main: bool,
    launcher: bool,
    television: bool,
    entries: Vec<Value>,
    truncated: bool,
}

fn class_name(package: &str, raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.len() > 512
        || raw.starts_with('@')
        || raw.chars().any(char::is_whitespace)
    {
        return None;
    }
    if raw.starts_with('.') {
        Some(format!("{package}{raw}"))
    } else if raw.contains('.') {
        Some(raw.to_owned())
    } else {
        Some(format!("{package}.{raw}"))
    }
}

impl Launchers {
    pub(super) fn start(
        &mut self,
        index: u32,
        tag: &str,
        attrs: &Map<String, Value>,
    ) -> Result<(), String> {
        if self.stack.len() >= 128 {
            return Err("Manifest nesting limit exceeded".into());
        }
        let parent = self.stack.last().map(|p| p.1);
        let attr = |key: &str| attrs.get(key).and_then(Value::as_str).unwrap_or_default();
        let node = match (parent, tag) {
            (None, "manifest") => {
                self.package = attr("package").to_owned();
                "manifest"
            }
            (Some("manifest"), "application") => "application",
            (Some("application"), "activity" | "activity-alias") => {
                let name = attr("name");
                let target = if tag == "activity-alias" {
                    attr("targetActivity")
                } else {
                    name
                };
                self.component = if self.package.is_empty() || self.package.len() > 256 {
                    None
                } else {
                    class_name(&self.package, name).zip(class_name(&self.package, target))
                };
                "component"
            }
            (Some("component"), "intent-filter") => {
                self.main = false;
                self.launcher = false;
                self.television = false;
                "filter"
            }
            (Some("filter"), "action") => {
                self.main |= attr("name") == "android.intent.action.MAIN";
                "child"
            }
            (Some("filter"), "category") => {
                self.launcher |= attr("name") == "android.intent.category.LAUNCHER";
                self.television |= attr("name") == "android.intent.category.LEANBACK_LAUNCHER";
                "child"
            }
            _ => "other",
        };
        self.stack.push((index, node));
        Ok(())
    }

    pub(super) fn end(&mut self, index: u32) -> Result<(), String> {
        let Some((open, node)) = self.stack.pop() else {
            return Err("Unexpected XML end tag".into());
        };
        if open != index {
            return Err("Mismatched XML end tag".into());
        }
        if node == "filter" && self.main && (self.launcher || self.television) {
            if let Some((component, activity)) = &self.component {
                if self.entries.len() < 16 {
                    self.entries
                        .push(json!({"component":component,"activity":activity,
                        "launcher":self.launcher,"leanback":self.television}));
                } else {
                    self.truncated = true;
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Value {
        if !self.stack.is_empty() {
            return json!({"status":"incomplete_xml","entries":[]});
        }
        json!({"status":"parsed","entries":self.entries,"truncated":self.truncated,
            "scope":"Declared MAIN filters only. Runtime availability and enabled state are not verified."})
    }
}

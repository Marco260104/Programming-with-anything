use plist::stream::Event;
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct Declarations {
    list: Option<&'static str>,
    url_types: bool,
    url_dict: bool,
    url_key: Option<bool>,
    schemes: bool,
    extension: bool,
    extension_key: Option<bool>,
    fields: serde_json::Map<String, Value>,
    partial: bool,
}

impl Declarations {
    pub(super) fn observe(&mut self, depth: usize, key: Option<&str>, event: &Event<'_>) {
        if depth == 1 {
            let Some(name) = key else { return };
            if name == "NSExtension" {
                self.extension = matches!(event, Event::StartDictionary(_));
                self.partial |= !self.extension;
                return;
            }
            let array = matches!(event, Event::StartArray(_));
            self.list = match name {
                "UIBackgroundModes" => Some("UIBackgroundModes"),
                "CFBundleSupportedPlatforms" => Some("CFBundleSupportedPlatforms"),
                "CFBundleURLTypes" => {
                    self.url_types = array;
                    self.partial |= !array;
                    None
                }
                _ => None,
            };
            if self.list.is_some() && !array {
                self.partial = true;
                self.list = None;
            }
            return;
        }
        if self.extension {
            if depth == 2 {
                self.extension_field(event);
            }
            return;
        }
        if depth == 2 && matches!(event, Event::EndCollection) {
            self.list = None;
            self.url_types = false;
            return;
        }
        if let Some(name) = self.list {
            if depth == 2 {
                self.record(name, event);
            }
            return;
        }
        if !self.url_types {
            return;
        }
        match depth {
            2 => {
                self.url_dict = matches!(event, Event::StartDictionary(_));
                self.partial |= !self.url_dict;
                self.url_key = None;
            }
            3 if self.url_dict => {
                if matches!(event, Event::EndCollection) {
                    self.partial |= self.url_key.is_some();
                    self.url_dict = false;
                } else if let Some(is_schemes) = self.url_key.take() {
                    self.schemes = is_schemes && matches!(event, Event::StartArray(_));
                    self.partial |= is_schemes && !self.schemes;
                } else if let Event::String(name) = event {
                    self.url_key = Some(name == "CFBundleURLSchemes");
                } else {
                    self.partial = true;
                }
            }
            4 if self.schemes => {
                if matches!(event, Event::EndCollection) {
                    self.schemes = false;
                } else {
                    self.record("CFBundleURLSchemes", event);
                }
            }
            _ => {}
        }
    }

    fn extension_field(&mut self, event: &Event<'_>) {
        const KEY: &str = "NSExtensionPointIdentifier";
        if matches!(event, Event::EndCollection) {
            self.extension = false;
            self.partial |= self.extension_key.is_some();
        } else if let Some(is_point) = self.extension_key.take() {
            if !is_point {
                return;
            }
            match event {
                Event::String(value)
                    if !value.is_empty()
                        && value.len() <= 192
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                        && !self.fields.contains_key(KEY) =>
                {
                    self.fields.insert(KEY.into(), json!(value));
                }
                _ => self.partial = true,
            }
        } else if let Event::String(key) = event {
            self.extension_key = Some(key == KEY);
        } else {
            self.partial = true;
        }
    }

    fn record(&mut self, key: &str, event: &Event<'_>) {
        let Event::String(value) = event else {
            self.partial = true;
            return;
        };
        if value.len() > 96
            || !value
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
        {
            self.partial = true;
            return;
        }
        let value = if key == "CFBundleURLSchemes" {
            value.to_ascii_lowercase()
        } else {
            value.to_string()
        };
        let items = self.fields.entry(key).or_insert_with(|| json!([]));
        if let Some(list) = items.as_array_mut() {
            if list.iter().any(|item| item == &value) {
                return;
            }
            if list.len() >= 16 {
                self.partial = true;
                return;
            }
            list.push(Value::String(value));
        }
    }

    pub(super) fn attach(self, fields: &mut Value) {
        for (key, value) in self.fields {
            fields[key] = value;
        }
        if self.partial {
            fields["declarations_partial"] = json!(true);
        }
    }
}

//! Local tools for a pasted Programming with anything reply. The caller approves each proposed patch.

use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::NamedTempFile;

const MAX_TOOL_JSON: usize = 80_000;
const MAX_CALLS: usize = 20;
const MAX_READ: usize = 128 * 1024;
const MAX_SOURCE: usize = 8 * 1024 * 1024;
const MAX_SEARCH_SOURCE: usize = 512 * 1024;
const MAX_SCANNED: usize = 10_000;
const MAX_PATCH_FILES: usize = 20;
const DEFAULT_EXCLUDES: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".cache",
    ".next",
    ".venv",
    "__pycache__",
];

type ToolResult<T> = Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Read(ReadArgs),
    Find(FindArgs),
    InspectBinary(InspectBinaryArgs),
    SearchBinaryStrings(SearchBinaryStringsArgs),
    InspectJavascript(InspectBinaryArgs),
    ApplyPatch { patch: String },
    ExecCommand(ExecArgs),
    WriteStdin,
    UpdatePlan(Value),
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InspectBinaryArgs {
    path: String,
    #[serde(default)]
    overlay_snapshot: bool,
    resource_config_hex: Option<String>,
    resource_apks: Option<Vec<String>>,
    resource_package_map: Option<Vec<crate::rea::resources::PackageRemap>>,
    code_address: Option<u64>,
    dex_method_index: Option<u32>,
    dex_method_query: Option<String>,
    dex_start: Option<u32>,
    dex_entry: Option<String>,
    dex_batch_from: Option<String>,
    ipa_component: Option<String>,
    #[serde(default)]
    dependencies_only: bool,
    js_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime_pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    android_lookup: Option<crate::rea::android_lookup::Lookup>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SearchBinaryStringsArgs { path: String, query: String }

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ExecArgs {
    pub cmd: String,
    pub workdir: Option<String>,
    #[serde(alias = "timeout")]
    pub timeout_ms: Option<u64>,
    #[serde(flatten)]
    _extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReadArgs {
    paths: Vec<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
    max_bytes: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FindArgs {
    query: String,
    path: Option<String>,
    #[serde(default)]
    mode: FindMode,
    include: Option<String>,
    exclude: Option<Vec<String>>,
    #[serde(default)]
    case_sensitive: bool,
    #[serde(default)]
    regex: bool,
    max_results: Option<usize>,
}

#[derive(Debug, Default, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum FindMode {
    #[default]
    Name,
    Content,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchArgs {
    patch: String,
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Read(_) => "read",
            Self::Find(_) => "find",
            Self::InspectBinary(_) => "inspect_binary",
            Self::SearchBinaryStrings(_) => "search_binary_strings",
            Self::InspectJavascript(_) => "inspect_javascript",
            Self::ApplyPatch { .. } => "apply_patch",
            Self::ExecCommand(_) => "exec_command",
            Self::WriteStdin => "write_stdin",
            Self::UpdatePlan(_) => "update_plan",
        }
    }

    /// Edits and commands change something outside the app; reads and plans do not.
    pub fn requires_approval(&self) -> bool {
        matches!(self, Self::ApplyPatch { .. } | Self::ExecCommand(_))
    }

    pub fn description(&self) -> String {
        match self {
            Self::Read(args) => args.paths.join(", "),
            Self::Find(args) => format!(
                "{} · {}",
                args.path.as_deref().unwrap_or("/workspace"),
                args.query
            ),
            Self::ApplyPatch { patch } => patch.clone(),
            Self::InspectBinary(args) => args.path.clone(),
            Self::InspectJavascript(args) => args.path.clone(),
            Self::SearchBinaryStrings(args) => format!("{} · {}", args.path, args.query),
            Self::ExecCommand(args) => args.cmd.clone(),
            Self::WriteStdin => String::new(),
            Self::UpdatePlan(plan) => plan_text(plan),
        }
    }
}

#[derive(Debug, Default)]
pub struct ParsedReply {
    pub markdown: String,
    pub actions: Vec<Action>,
    pub diagnostics: Vec<String>,
}

#[derive(Deserialize)]
struct Envelope {
    name: String,
    arguments: Value,
    id: Option<String>,
}

/// Only a complete, explicitly marked envelope can become a local action.
pub fn parse_reply(source: &str) -> ParsedReply {
    let mut reply = ParsedReply::default();
    let mut seen_ids = HashSet::new();
    let mut lines = source.split_inclusive('\n');
    let mut prose_fence = None;
    while let Some(line) = lines.next() {
        let fence = markdown_fence(line);
        if let Some((marker, width)) = prose_fence {
            if fence.is_some_and(|(c, n, rest)| c == marker && n >= width && rest.is_empty()) {
                prose_fence = None;
            }
            reply.markdown.push_str(line);
            continue;
        }
        if let Some((marker, width, label)) = fence {
            if label.eq_ignore_ascii_case("programming-with-anything-tool") {
                let mut body = String::new();
                let mut too_large = false;
                let mut closed = false;
                for next in lines.by_ref() {
                    if markdown_fence(next)
                        .is_some_and(|(c, n, rest)| c == marker && n >= width && rest.is_empty())
                    {
                        closed = true;
                        break;
                    }
                    collect_body(&mut body, &mut too_large, next);
                }
                if closed && !too_large {
                    add_envelope(&body, &mut reply, &mut seen_ids);
                } else {
                    add_diagnostic(&mut reply, "Invalid or incomplete programming-with-anything-tool fence.");
                }
                continue;
            }
            prose_fence = Some((marker, width));
        }
        let trimmed = line.trim();
        if let Some(initial) = trimmed.strip_prefix("<programming-with-anything-tool>") {
            let mut body = String::new();
            let mut too_large = false;
            let mut part = initial;
            loop {
                if let Some((json, after)) = part.rsplit_once("</programming-with-anything-tool>")
                    && after.trim().is_empty()
                {
                    collect_body(&mut body, &mut too_large, json);
                    if too_large {
                        add_diagnostic(&mut reply, "Programming with anything tool call exceeds the size limit.");
                    } else {
                        add_envelope(&body, &mut reply, &mut seen_ids);
                    }
                    break;
                }
                collect_body(&mut body, &mut too_large, part);
                if !part.ends_with('\n') {
                    collect_body(&mut body, &mut too_large, "\n");
                }
                let Some(next) = lines.next() else {
                    add_diagnostic(&mut reply, "Incomplete programming-with-anything-tool envelope.");
                    break;
                };
                part = next;
            }
            continue;
        }
        reply.markdown.push_str(line);
    }
    reply.markdown = reply.markdown.trim().to_owned();
    reply
}

fn markdown_fence(line: &str) -> Option<(char, usize, &str)> {
    // A deeply indented fence is a displayed example, not a top-level tool instruction.
    let stripped = line.trim_start_matches(' ');
    if line.len() - stripped.len() > 3 {
        return None;
    }
    let marker = stripped.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let width = stripped.bytes().take_while(|&b| b == marker as u8).count();
    (width >= 3).then(|| (marker, width, stripped[width..].trim()))
}

fn collect_body(body: &mut String, too_large: &mut bool, part: &str) {
    if body.len() + part.len() > MAX_TOOL_JSON {
        *too_large = true;
    }
    if !*too_large {
        body.push_str(part);
    }
}

fn add_diagnostic(reply: &mut ParsedReply, diagnostic: impl Into<String>) {
    if reply.diagnostics.len() < MAX_CALLS {
        reply.diagnostics.push(diagnostic.into());
    }
}

fn add_envelope(body: &str, reply: &mut ParsedReply, seen_ids: &mut HashSet<String>) {
    if reply.actions.len() >= MAX_CALLS {
        add_diagnostic(reply, "Too many local tool calls in a single reply.");
        return;
    }
    let parsed = serde_json::from_str::<Envelope>(body)
        .map_err(|error| format!("Invalid programming-with-anything-tool JSON: {error}"))
        .and_then(|envelope| {
            let action = decode_action(envelope.name.trim(), envelope.arguments)?;
            Ok((envelope.id, action))
        });
    match parsed {
        Ok((id, action)) => {
            if !reply.actions.contains(&action) && id.is_none_or(|id| seen_ids.insert(id)) {
                reply.actions.push(action);
            }
        }
        Err(error) => add_diagnostic(reply, error),
    }
}

fn decode_action(name: &str, args: Value) -> ToolResult<Action> {
    let args = match args {
        Value::String(text) => serde_json::from_str(&text)
            .map_err(|error| format!("Invalid {name} arguments: {error}"))?,
        args => args,
    };
    match name {
        "read" => serde_json::from_value(args).map(Action::Read),
        "find" => serde_json::from_value(args).map(Action::Find),
        "inspect_binary" => serde_json::from_value(args).map(Action::InspectBinary),
        "search_binary_strings" => serde_json::from_value(args).map(Action::SearchBinaryStrings),
        "inspect_javascript" => serde_json::from_value(args).map(Action::InspectJavascript),
        "apply_patch" => serde_json::from_value::<PatchArgs>(args)
            .map(|args| Action::ApplyPatch { patch: args.patch }),
        "exec_command" => serde_json::from_value(args).map(Action::ExecCommand),
        "write_stdin" => return Ok(Action::WriteStdin),
        "update_plan" => return Ok(Action::UpdatePlan(args)),
        _ => {
            return Err(format!(
                "Unsupported local tool: {}",
                &name[..name.floor_char_boundary(80)]
            ));
        }
    }
    .map_err(|error| format!("Invalid {name} arguments: {error}"))
}

fn rea_path_pattern() -> Regex {
    Regex::new(r#"(?i)(?:"(/workspace/[^"\r\n]+)"|`(/workspace/[^`\r\n]+)`|(/workspace/[^\s"`]+))"#).expect("valid REA path pattern")
}

pub fn rea_target_only(draft: &str) -> bool {
    let Some(rest) = draft.trim().strip_prefix("@rea ").map(str::trim) else { return false };
    let Some(path) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return false };
    path.starts_with("/workspace/") && path.len() > "/workspace/".len() && !path.contains(['"', '\r', '\n'])
}

pub fn rea_shortcuts(draft: &str) -> &'static [&'static str] {
    if !rea_target_only(draft) { return &[]; }
    let path = draft.trim_end().trim_end_matches('"');
    match Path::new(path).extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("apk") => &["/method *", "/overlays"],
        Some(ext) if ext.eq_ignore_ascii_case("dex") => &["/method *"],
        Some(ext) if ["exe","dll","so","elf","dylib","macho"].iter().any(|e| ext.eq_ignore_ascii_case(e)) => &["/dependencies"],
        None => &["/dependencies"],
        _ => &[],
    }
}

pub fn rea_command_target(draft: &str) -> Option<&str> {
    let (target, tail) = draft.trim().split_once("\" ")?;
    let target = &draft.trim()[..target.len() + 1];
    if !rea_target_only(target) { return None; }
    let mut words = tail.split_whitespace();
    let valid = match words.next()? {
        "/ipa" => words.next().is_some_and(valid_ipa_id),
        "/overlays" | "/dependencies" => true,
        "/runtime" => words.next()?.parse::<std::num::NonZeroU32>().is_ok(),
        "/android-lookup" => words.next().is_some() && words.next()?.parse::<u32>().is_ok() && words.next().is_some(),
        "/addr" => words.next()?.strip_prefix("0x").is_some_and(|v| u64::from_str_radix(v, 16).is_ok()),
        "/js" => words.next().is_some(),
        "/dex" => words.next()?.parse::<u32>().is_ok() && rea_dex_suffix(words.next()),
        "/method" => {
            words.next()?;
            match words.next() {
                None => true,
                Some("/batch") => words.next().is_some_and(valid_dex_entry),
                Some("/page") => words.next()?.parse::<u32>().is_ok() && rea_dex_suffix(words.next()),
                _ => false,
            }
        }
        _ => false,
    };
    (valid && words.next().is_none()).then_some(target)
}

fn rea_dex_suffix(word: Option<&str>) -> bool {
    word.is_none_or(|entry| entry.strip_prefix("classes").and_then(|s| s.strip_suffix(".dex"))
        .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit())))
}

pub fn rea_insert_target(draft: &str, path: &str) -> String {
    if let Some(target) = rea_command_target(draft) {
        if target == format!("@rea \"{path}\"") { return draft.to_owned(); }
        return format!("@rea \"{path}\" ");
    }
    if crate::exchange::mentions_rea(draft) {
        let pattern = rea_path_pattern();
        let matches: Vec<_> = pattern.captures_iter(draft).take(2).collect();
        if let [selected] = matches.as_slice() {
            let whole = selected.get(0).expect("match exists");
            let end = if let Some(unquoted) = selected.get(3) {
                unquoted.start() + unquoted.as_str().trim_end_matches([',', ';', ':', ')']).len()
            } else { whole.end() };
            let mut result = String::with_capacity(draft.len() + path.len() + 2);
            result.push_str(&draft[..whole.start()]);
            result.push('"');
            result.push_str(path);
            result.push('"');
            result.push_str(&draft[end..]);
            if end == draft.len() { result.push(' '); }
            return result;
        }
    }
    let mut result = draft.to_owned();
    if !result.trim().is_empty() && !result.ends_with(char::is_whitespace) { result.push(' '); }
    if !crate::exchange::mentions_rea(&result) { result.push_str("@rea "); }
    result.push('"');
    result.push_str(path);
    result.push_str("\" ");
    result
}

fn rea_locale(tag: &str) -> Option<String> {
    let (language, region) = tag.split_once('-').map_or((tag, None), |(l, r)| (l, Some(r)));
    let valid = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic());
    if !valid(language) || region.is_some_and(|r| !valid(r)) { return None; }
    let mut bytes = [0u8; 8];
    bytes[4..6].copy_from_slice(language.to_ascii_lowercase().as_bytes());
    if let Some(country) = region { bytes[6..8].copy_from_slice(country.to_ascii_uppercase().as_bytes()); }
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn rea_initial_action(request: &str) -> Option<Action> {
    if !crate::exchange::mentions_rea(request) { return None; }
    let paths = rea_path_pattern();
    let mut candidates = Vec::new();
    for captures in paths.captures_iter(request) {
        let raw = (1..=3).find_map(|i| captures.get(i))?.as_str();
        let path = if captures.get(3).is_some() { raw.trim_end_matches([',', ';', ':', ')']) } else { raw };
        if !candidates.iter().any(|old: &&str| *old == path) { candidates.push(path); }
    }
    if candidates.len() != 1 { return None; }
    let path = candidates[0];
    let ext = Path::new(path).extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut args = InspectBinaryArgs {
        path: path.to_owned(),
        overlay_snapshot: false,
        resource_config_hex: None,
        resource_apks: None,
        resource_package_map: None,
        code_address: None,
        dex_method_index: None,
        dex_method_query: None,
        dex_start: None,
        dex_entry: None,
        dex_batch_from: None,
        ipa_component: None,
        dependencies_only: false,
        js_symbol: None,
        runtime_pid: None,
        android_lookup: None,
    };
    let message = paths.replace_all(request, " ");
    let mut words = message.split_whitespace();
    if words.any(|word| word == "/runtime") {
        args.runtime_pid = Some(words.next()?.parse().ok()?);
    }
    let mut words = message.split_whitespace();
    if words.any(|word| word == "/android-lookup") {
        args.android_lookup = Some(crate::rea::android_lookup::Lookup {
            serial: words.next()?.to_owned(), user: words.next()?.parse().ok()?, resource: words.next()?.to_owned(),
        });
    }
    if Path::new(path).file_name().is_some_and(|n| n.eq_ignore_ascii_case("package.json")) {
        return Some(Action::InspectJavascript(args));
    }
    if matches!(ext.as_str(), "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx") {
        let mut words = message.split_whitespace();
        if words.any(|word| word == "/js") {
            args.js_symbol = Some(words.next()?.to_owned());
        }
    }
    if ext == "ipa" {
        let mut words = message.split_whitespace();
        if words.any(|word| word == "/ipa") {
            args.ipa_component = Some(words.next()?.to_owned());
        }
    }
    if !matches!(ext.as_str(), "apk" | "dex" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx") {
        let mut words = message.split_whitespace();
        args.dependencies_only = words.clone().any(|word| word == "/dependencies");
        if words.any(|word| word == "/addr") {
            let raw = words.next()?;
            args.code_address = Some(u64::from_str_radix(raw.strip_prefix("0x")?, 16).ok()?);
        }
    }
    if matches!(ext.as_str(), "apk" | "dex") {
        let mut words = message.split_whitespace();
        args.overlay_snapshot = ext == "apk" && words.clone().any(|w| w == "/overlays");
        let mut locale = words.clone();
        if ext == "apk" && locale.any(|word| word == "/locale") {
            args.resource_config_hex = Some(rea_locale(locale.next()?)?);
        }
        match words.find(|word| matches!(*word, "/metodo" | "/método" | "/method" | "/dex")) {
            Some("/dex") => {
                args.dex_method_index = Some(words.next()?.parse().ok()?);
                if ext == "apk" { args.dex_entry = Some(words.next()?.to_owned()); }
            }
            Some(_) => {
                args.dex_method_query = Some(words.next().unwrap_or_default().to_owned());
                match words.next() {
                    Some("/page") => {
                        args.dex_start = Some(words.next()?.parse().ok()?);
                        if ext == "apk" { args.dex_entry = Some(words.next()?.to_owned()); }
                    }
                    Some("/batch") if ext == "apk" => args.dex_batch_from = Some(words.next()?.to_owned()),
                    _ => {}
                }
            }
            None => {}
        }
    }
    match ext.as_str() {
        "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" => Some(Action::InspectJavascript(args)),
        _ => Some(Action::InspectBinary(args)),
    }
}

#[derive(Clone, serde::Serialize)]
pub struct MethodChoice {
    pub kind: &'static str,
    pub label: String,
    pub command: String,
}

#[path = "rea_call_choices.rs"]
mod call_choices;

fn initial_method_choices(content: &str) -> Vec<MethodChoice> {
    if (!content.contains("\"methods\"") && !content.contains("\"launchers\"")) || content.contains("\"dex_method_index\"") {
        return Vec::new();
    }
    #[derive(Deserialize)]
    struct Report {
        path: String,
        format: String,
        code: Option<Code>,
        dex: Option<Vec<Entry>>,
        manifest: Option<Manifest>,
    }
    #[derive(Deserialize)]
    struct Manifest { launchers: Option<Launchers> }
    #[derive(Deserialize)]
    struct Launchers { entries: Vec<Launcher> }
    #[derive(Deserialize)]
    struct Launcher { activity: String }
    #[derive(Deserialize)]
    struct Entry { name: String, analysis: Option<Analysis> }
    #[derive(Deserialize)]
    struct Analysis { code: Option<Code> }
    #[derive(Deserialize)]
    struct Code { methods: Option<Vec<Method>> }
    #[derive(Deserialize)]
    struct Method {
        method_index: u16,
        name: String,
        code: Option<serde::de::IgnoredAny>,
        identity: Option<Identity>,
    }
    #[derive(Deserialize)]
    struct Identity { class: String, prototype: Option<Value> }
    let Ok(report) = serde_json::from_str::<Report>(content) else { return Vec::new() };
    let path = report.path;
    if !path.starts_with("/workspace/") || path.len() > 1024 || path.contains(['"', '\n', '\r']) {
        return Vec::new();
    }
    let mut groups = Vec::new();
    let mut choices = Vec::new();
    match report.format.as_str() {
        "Android DEX" if path.to_ascii_lowercase().ends_with(".dex") => {
            groups.push((String::new(), report.code));
        }
        "APK (ZIP directory)" if path.to_ascii_lowercase().ends_with(".apk") => {
            if let Some(launchers) = report.manifest.and_then(|m| m.launchers) {
                let mut seen = std::collections::HashSet::new();
                for entry in launchers.entries {
                    let class = entry.activity;
                    if class.len() > 122 || !class.split('.').all(|part| !part.is_empty()
                        && part.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$')))
                        || !seen.insert(class.clone()) { continue; }
                    choices.push(MethodChoice {
                        kind: "launcher",
                        command: format!("@rea \"{path}\" /method class:{class} "),
                        label: class,
                    });
                    if choices.len() == 4 { break; }
                }
            }
            for entry in report.dex.unwrap_or_default().into_iter().take(4) {
                if valid_dex_entry(&entry.name) {
                    groups.push((format!(" {}", entry.name), entry.analysis.and_then(|a| a.code)));
                }
            }
        }
        _ => return Vec::new(),
    }
    let has_launcher = !choices.is_empty();
    if has_launcher {
        choices.push(MethodChoice {
            kind: "browse",
            label: String::new(),
            command: format!("@rea \"{path}\" /method * "),
        });
        return choices;
    }
    for (suffix, code) in groups {
        let Some(methods) = code.and_then(|code| code.methods) else { continue };
        for method in methods.into_iter().filter(|m| m.code.is_some()).take(6) {
            let index = method.method_index;
            let owner = method.identity.as_ref().map_or("", |id| id.class.as_str());
            let parameters = method.identity.as_ref().and_then(|id| id.prototype.as_ref())
                .and_then(|prototype| prototype["parameters"].as_array()).map(Vec::as_slice);
            let title = dex_choice_title(owner, &method.name, parameters);
            choices.push(MethodChoice {
                kind: "method",
                label: title,
                command: format!("@rea \"{path}\" /dex {index}{suffix} "),
            });
        }
        choices.push(MethodChoice {
            kind: "browse",
            label: suffix.trim().to_owned(),
            command: format!("@rea \"{path}\" /method * /page 0{suffix} "),
        });
    }
    choices
}

fn dex_choice_title(owner: &str, method: &str, parameters: Option<&[Value]>) -> String {
    let short_class = |descriptor: &str| {
        descriptor.trim_start_matches('L').trim_end_matches(';').rsplit('/').next().unwrap_or_default().to_owned()
    };
    let mut title = if owner.is_empty() { method.to_owned() } else { format!("{}.{method}", short_class(owner)) };
    if let Some(parameters) = parameters {
        let mut names: Vec<_> = parameters.iter().take(4).map(|parameter| {
            let descriptor = parameter.as_str().unwrap_or("?");
            let element = descriptor.trim_start_matches('[');
            let base = match element {
                "Z" => "boolean".into(), "B" => "byte".into(), "C" => "char".into(),
                "S" => "short".into(), "I" => "int".into(), "J" => "long".into(),
                "F" => "float".into(), "D" => "double".into(), _ => short_class(element),
            };
            format!("{base}{}", "[]".repeat((descriptor.len() - element.len()).min(4)))
        }).collect();
        if parameters.len() > 4 { names.push("…".into()); }
        title.push_str(&format!("({})", names.join(", ")));
    }
    title.chars().filter(|c| !c.is_control()).take(88).collect()
}

fn valid_dex_entry(entry: &str) -> bool {
    entry.len() <= 64 && entry.strip_prefix("classes")
        .and_then(|s| s.strip_suffix(".dex")).is_some_and(|n| n.is_empty() ||
            (n != "1" && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())))
}

fn valid_ipa_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn ipa_choices(content: &str) -> Vec<MethodChoice> {
    #[derive(Deserialize)]
    struct Report { format: String, path: String, components: Vec<Component> }
    #[derive(Deserialize)]
    struct Component { id: String, folder: String, executable: String }
    let Ok(report) = serde_json::from_str::<Report>(content) else { return Vec::new() };
    let path = report.path;
    if report.format != "IPA" || !path.starts_with("/workspace/") || !path.to_ascii_lowercase().ends_with(".ipa")
        || path.len() > 1024 || path.contains('"') || path.chars().any(char::is_control) { return Vec::new(); }
    report.components.into_iter().take(16).filter(|c| valid_ipa_id(&c.id)).map(|c| {
        let label = format!("{} · {}", c.folder, c.executable).chars().filter(|c| !c.is_control()).take(128).collect();
        MethodChoice { kind: "bundle_executable", label, command: format!("@rea \"{path}\" /ipa {} ", c.id) }
    }).collect()
}

pub fn method_choices(name: &str, content: &str) -> Vec<MethodChoice> {
    if name == "inspect_javascript" {
        return crate::rea::javascript::choices(content);
    }
    if name != "inspect_binary" { return Vec::new(); }
    if content.len() <= 4 * 1024 * 1024 && content.contains("\"IPA\"") && content.contains("\"components\"") {
        return ipa_choices(content);
    }
    if content.len() <= 65536 && content.contains("\"Linux desktop entry\"") {
        return desktop_entry::choice(content).into_iter().collect();
    }
    if content.len() <= 65536 && content.contains("\"macOS app\"") {
        return mac_bundle::choice(content).into_iter().collect();
    }
    if !content.contains("\"dex_method_query\"") {
        let mut choices = initial_method_choices(content);
        if content.contains("\"declared_method\"") || content.contains("\"same_class_definition\"") {
            let start = choices.iter().take_while(|c| matches!(c.kind, "launcher" | "browse")).count();
            choices.splice(start..start, call_choices::collect(content));
        }
        return choices;
    }
    if content.len() > 512 * 1024 { return Vec::new(); }
    let Ok(report) = serde_json::from_str::<Value>(content) else { return Vec::new() };
    let path = report["path"].as_str().or_else(|| report["dex"].as_str()).unwrap_or("");
    if !path.starts_with("/workspace/") || path.contains(['"', '\n', '\r']) || path.len() > 1024 {
        return Vec::new();
    }
    let apk = path.to_ascii_lowercase().ends_with(".apk");
    if !apk && !path.to_ascii_lowercase().ends_with(".dex") { return Vec::new(); }
    let mut choices = Vec::new();
    let valid_entry = valid_dex_entry;
    let continuation = |start: u64, entry: &str| -> Option<MethodChoice> {
        let query = report["dex_method_query"].as_str()?;
        if query.is_empty() || query.len() > 128 || query.chars().any(|c| c.is_whitespace() || c.is_control())
            || query.contains("/workspace/") || start > 65535 || (apk && !valid_entry(entry)) {
            return None;
        }
        let suffix = if apk { format!(" {entry}") } else { String::new() };
        Some(MethodChoice {
            kind: if start == 0 { "pending" } else { "next" },
            label: entry.to_owned(),
            command: format!("@rea \"{path}\" /method {query} /page {start}{suffix} "),
        })
    };
    let pages = report["pages"].as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&report));
    let mut navigation = Vec::new();
    for page in pages {
        let entry = page["dex"].as_str().unwrap_or("");
        if apk && !valid_entry(entry) {
            continue;
        }
        let mut matches: Vec<_> = page["search"]["matches"].as_array().into_iter().flatten().collect();
        if report["dex_method_query"].as_str().is_some_and(|query| query.starts_with("class:")) {
            matches.sort_by_key(|item| match item["name"].as_str().unwrap_or_default() {
                "onCreate" => 0,
                "onStart" | "onResume" | "onNewIntent" => 1,
                name if name.contains('$') => 3,
                _ => 2,
            });
        }
        for item in matches {
            if choices.len() == 56 { break; }
            if item["has_code"] != true { continue; }
            let Some(index) = item["method_index"].as_u64().filter(|i| *i <= 65535) else { continue };
            let Some(method) = item["name"].as_str() else { continue };
            let title = dex_choice_title(item["class"].as_str().unwrap_or(""), method,
                item["prototype"]["parameters"].as_array().map(Vec::as_slice));
            let suffix = if apk { format!(" {entry}") } else { String::new() };
            choices.push(MethodChoice {
                kind: "method",
                label: if apk { format!("{title} · {entry}") } else { title },
                command: format!("@rea \"{path}\" /dex {index}{suffix} "),
            });
        }
        if let Some(start) = page["search"]["next_dex_start"].as_u64() {
            navigation.extend(continuation(start, entry));
        }
    }
    choices.extend(navigation);
    if apk {
        if let Some(first) = report["next_batch_from"].as_str() {
            if let Some(mut choice) = continuation(0, first) {
                choice.kind = "dex_batch";
                choice.label = first.to_owned();
                choice.command = format!("@rea \"{path}\" /method {} /batch {first} ", report["dex_method_query"].as_str().unwrap_or_default());
                choices.push(choice);
            }
        }
        for entry in report["pending_entries"].as_array().into_iter().flatten().take(16) {
            if let Some(name) = entry.as_str() { choices.extend(continuation(0, name)); }
        }
    }
    choices
}

pub fn rea_target(root: &Path, path: &Path) -> ToolResult<String> {
    let workspace = Workspace::new(root)?;
    let relative = path.strip_prefix(root).map_err(|_| "Choose a file inside the selected project.")?;
    let virtual_path = format!("/workspace/{}", relative.to_string_lossy().replace('\\', "/"));
    if virtual_path.contains('"') || virtual_path.contains('\n') || virtual_path.contains('\r') {
        return Err("This file name cannot be represented in the chat.".into());
    }
    let resolved = workspace.resolve(&virtual_path)?;
    if !resolved.is_file() && !mac_bundle::is_bundle(&resolved) { return Err("Choose a regular file or macOS app.".into()); }
    Ok(virtual_path)
}

pub const REA_FILTERS: &[(&str, &[&str])] = &[
    ("Android", &["apk", "dex", "idmap"]),
    ("Windows", &["exe", "dll"]),
    ("iPhone", &["ipa"]),
    ("macOS", &["plist", "dylib", "macho"]),
    ("Linux", &["desktop", "elf", "so"]),
    ("JavaScript / TypeScript", &["js", "jsx", "ts", "tsx", "mjs", "cjs", "json"]),
    ("Firmware", &["bin", "img", "uimage"]),
];

pub fn rea_format_hint(format: &str) -> [&'static str; 2] {
    match format {
        "Android" => [
            "Elige un APK o DEX y pulsa Métodos. Cambia * por un nombre para filtrar. En APK, usa /locale es-EC para inspeccionar recursos regionales o /android-lookup SERIAL USUARIO tipo/nombre para consultar un dispositivo conectado por ADB.",
            "Pick an APK or DEX and choose Methods. Replace * with a name to filter. For APKs, use /locale es-EC to inspect regional resources or /android-lookup SERIAL USER type/name to query a device connected through ADB.",
        ],
        "Windows" => [
            "Elige un EXE o DLL y pulsa Dependencias para ver las bibliotecas declaradas. Si el EXE ya se ejecuta en Windows, añade /runtime PID para consultar sus módulos cargados.",
            "Pick an EXE or DLL and choose Dependencies to see declared libraries. If the EXE is already running on Windows, append /runtime PID to inspect its loaded modules.",
        ],
        "iPhone" => [
            "Elige un IPA. En el informe, pulsa el nombre de la app o de una extensión para revisar su ejecutable.",
            "Pick an IPA. In the report, select the app or an extension to inspect its executable.",
        ],
        "macOS" => [
            "Elige MiApp.app/Contents/Info.plist y abre el ejecutable desde el informe. En un Mach-O, pulsa Dependencias.",
            "Pick MyApp.app/Contents/Info.plist and open its executable from the report. For a Mach-O file, choose Dependencies.",
        ],
        "Linux" => [
            "Elige un lanzador .desktop o un ELF. En el ejecutable, pulsa Dependencias para ver las bibliotecas declaradas.",
            "Pick a .desktop launcher or ELF file. For an executable, choose Dependencies to see declared libraries.",
        ],
        "JavaScript / TypeScript" => [
            "Elige package.json para ver los módulos de entrada o un archivo fuente para explorar declaraciones y referencias.",
            "Pick package.json for entry modules or a source file to browse declarations and references.",
        ],
        "Firmware" => [
            "Elige una imagen U-Boot clásica para consultar los CRC32 o una imagen Android boot o vendor boot para ver los rangos declarados de sus secciones.",
            "Pick a legacy U-Boot image for CRC32 checks or an Android boot or vendor boot image for its declared section ranges.",
        ],
        _ => [
            "Elige un archivo del proyecto o filtra por plataforma. El archivo se analiza en la computadora.",
            "Choose a project file or filter by platform. The file is analyzed on the computer.",
        ],
    }
}

pub fn rea_files(root: &Path, directory: &str, query: &str, filter: &str) -> ToolResult<Value> {
    let extensions = if filter.is_empty() { None } else {
        Some(REA_FILTERS.iter().find(|(name, _)| *name == filter).ok_or("Unknown REA filter")?.1)
    };
    let workspace = Workspace::new(root)?;
    let dir = workspace.resolve_existing_dir(directory)?;
    let query = query.to_lowercase();
    let mut entries = Vec::new();
    let mut truncated = false;
    for result in fs::read_dir(&dir).map_err(|e| format!("Cannot list folder: {e}"))? {
        let entry = result.map_err(|e| e.to_string())?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if name.eq_ignore_ascii_case(".git") || (!query.is_empty() && !name.to_lowercase().contains(&query)) { continue; }
        let metadata = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        if is_redirect(&metadata) || !(metadata.is_file() || metadata.is_dir()) { continue; }
        if metadata.is_file() && let Some(extensions) = extensions {
            let ext = Path::new(&name).extension().and_then(|s| s.to_str()).unwrap_or("");
            let matches = match ext.to_ascii_lowercase().as_str() {
                "json" => name.eq_ignore_ascii_case("package.json") && extensions.contains(&"json"),
                "plist" => name == "Info.plist" && extensions.contains(&"plist"),
                "" => matches!(filter, "macOS" | "Linux"),
                _ => extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)),
            };
            if !matches { continue; }
        }
        if entries.len() == 500 { truncated = true; break; }
        let path = workspace.display(&entry.path());
        entries.push(serde_json::json!({"name":name,"path":path,"directory":metadata.is_dir()}));
    }
    entries.sort_by(|a, b| b["directory"].as_bool().cmp(&a["directory"].as_bool()).then_with(|| a["name"].as_str().cmp(&b["name"].as_str())));
    let parent = dir.parent().filter(|p| p.starts_with(&workspace.root)).map(|p| workspace.display(p));
    Ok(serde_json::json!({"path":workspace.display(&dir),"parent":parent,"entries":entries,"truncated":truncated,"filters":REA_FILTERS,"hint":rea_format_hint(filter)}))
}

fn inspection_payload<'a>(name: &str, content: &'a str) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    if !matches!(name, "inspect_binary" | "inspect_javascript" | "search_binary_strings")
        || content.len() < 4096 || !content.contains('\n')
        || !content.trim_start().starts_with('{')
        || serde_json::from_str::<serde::de::IgnoredAny>(content).is_err()
    {
        return Cow::Borrowed(content);
    }
    // Preserve escapes, numeric spelling and field order without building a JSON tree.
    let mut quoted = false;
    let mut escaped = false;
    let mut compact = String::with_capacity(content.len() / 2);
    let mut start = 0;
    for (i, byte) in content.bytes().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b' ' | b'\r' | b'\n' | b'\t' if !quoted => {
                if start < i { compact.push_str(&content[start..i]); }
                start = i + 1;
            }
            _ => {}
        }
    }
    compact.push_str(&content[start..]);
    Cow::Owned(compact)
}

pub fn format_result(name: &str, content: &str) -> String {
    #[derive(serde::Serialize)]
    struct ResultBlock<'a> {
        name: &'a str,
        content: &'a str,
    }
    let payload = inspection_payload(name, content);
    let mut bytes = Vec::with_capacity(payload.len() + payload.len() / 6 + 96);
    bytes.extend_from_slice(b"```programming-with-anything-result\n");
    serde_json::to_writer(&mut bytes, &ResultBlock { name, content: &payload })
        .expect("serializing strings to a byte buffer");
    bytes.extend_from_slice(b"\n```");
    String::from_utf8(bytes).expect("JSON string encoding is UTF-8")
}

pub fn execute(root: &Path, action: &Action, approved: bool) -> ToolResult<String> {
    if action.requires_approval() && !approved {
        return Err("This patch requires the user's approval.".to_owned());
    }
    let workspace = Workspace::new(root)?;
    match action {
        Action::Read(args) => read_paths(&workspace, args),
        Action::Find(args) => find(&workspace, args),
        Action::InspectBinary(args) => {
            if args.js_symbol.is_some() { return Err("js_symbol requires inspect_javascript".into()); }
            let path = workspace.resolve(&args.path)?;
            if args.runtime_pid.is_some() || args.android_lookup.is_some() {
                if args.dependencies_only || args.overlay_snapshot || args.resource_config_hex.is_some()
                    || args.resource_apks.is_some() || args.resource_package_map.is_some() || args.code_address.is_some()
                    || args.dex_method_query.is_some() || args.dex_start.is_some() || args.dex_method_index.is_some()
                    || args.dex_entry.is_some() || args.dex_batch_from.is_some() || args.ipa_component.is_some() {
                    return Err("Runtime observations cannot be combined with static inspection options".into());
                }
                let display = workspace.display(&path);
                return match (args.runtime_pid, &args.android_lookup) {
                    (Some(pid), None) => crate::rea::runtime::inspect(&path, &display, pid),
                    (None, Some(lookup)) if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apk")) => {
                        crate::rea::android_lookup::inspect(&path, &display, lookup)
                    }
                    (None, Some(_)) => Err("Android resource lookup requires an APK target".into()),
                    _ => Err("Choose one runtime observation".into()),
                };
            }
            let supplied = args.resource_apks.as_deref().unwrap_or(&[]);
            if supplied.len() > 4 { return Err("At most four resource APKs may be supplied.".into()); }
            let paths = supplied.iter().map(|p| workspace.resolve(p)).collect::<Result<Vec<_>, _>>()?;
            if args.dependencies_only {
                if args.overlay_snapshot || args.resource_config_hex.is_some() || args.resource_apks.is_some()
                    || args.resource_package_map.is_some() || args.code_address.is_some() || args.dex_method_query.is_some()
                    || args.dex_start.is_some() || args.dex_method_index.is_some() || args.dex_entry.is_some()
                    || args.dex_batch_from.is_some() || args.ipa_component.is_some() {
                    return Err("Dependency summary requires only a binary path".into());
                }
                let display = workspace.display(&path);
                let output = crate::rea::inspect_with_options(&path, &display, None, &[], &[], crate::rea::NativeMode::Dependencies, None)?;
                return crate::rea::dependencies::summarize(&output, &display);
            }
            if let Some(first) = args.dex_batch_from.as_deref() {
                if !valid_dex_entry(first) || args.dex_start.is_some() || args.dex_entry.is_some()
                    || args.dex_method_query.is_none() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apk")) {
                    return Err("DEX batch search requires an APK, a method query and a valid starting DEX entry".into());
                }
            }
            let method = match (args.dex_method_index, args.dex_method_query.as_deref(), args.dex_start) {
                (Some(index), None, None) => Some(crate::rea::DexQuery::Index(index)),
                (None, Some(text), start) if !text.trim().is_empty() && text.len() <= 128 => {
                    Some(match args.dex_batch_from.as_deref() {
                        Some(first) => crate::rea::DexQuery::Batch(text.trim(), first),
                        None => crate::rea::DexQuery::Search(text.trim(), start.unwrap_or(0)),
                    })
                }
                (None, None, None) if args.dex_entry.is_none() => None,
                _ => return Err("Choose dex_method_index or a nonempty dex_method_query up to 128 bytes. dex_start is for searches only.".into()),
            };
            if let Some(id) = args.ipa_component.as_deref() {
                if method.is_some() || args.overlay_snapshot || args.code_address.is_some() || args.resource_config_hex.is_some()
                    || !paths.is_empty() || args.resource_package_map.is_some() {
                    return Err("IPA component selection cannot be combined with other options".into());
                }
                return crate::rea::ipa_component(&path, &workspace.display(&path), id);
            }
            if args.overlay_snapshot && (method.is_some() || !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("apk"))) {
                return Err("Overlay snapshots require an APK manifest inspection.".into());
            }
            if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("desktop")) {
                if method.is_some() || args.code_address.is_some() || args.resource_config_hex.is_some() || !paths.is_empty() || args.resource_package_map.is_some() {
                    return Err("Desktop entries do not support binary options.".into());
                }
                return desktop_entry::inspect(&workspace, &path);
            }
            if let Some(bundle) = mac_bundle::root(&path) {
                if method.is_some() || args.code_address.is_some() || args.resource_config_hex.is_some() || !paths.is_empty() || args.resource_package_map.is_some() {
                    return Err("Select a bundle executable before requesting binary options.".into());
                }
                return mac_bundle::inspect(&workspace, bundle);
            }
            let output = crate::rea::inspect_with_options(&path, &workspace.display(&path), args.resource_config_hex.as_deref(), &paths, args.resource_package_map.as_deref().unwrap_or(&[]), crate::rea::NativeMode::Inspect(args.code_address), method.map(|index| (index, args.dex_entry.as_deref())))?;
            if args.overlay_snapshot { overlay_snapshot::attach(&workspace, &path, output) } else { Ok(output) }
        },
        Action::SearchBinaryStrings(args) => {
            let path = workspace.resolve(&args.path)?;
            crate::rea::search_strings(&path, &workspace.display(&path), &args.query)
        },
        Action::InspectJavascript(args) => {
            if args.runtime_pid.is_some() || args.android_lookup.is_some() {
                return Err("Runtime observation requires a binary target".into());
            }
            if args.overlay_snapshot || args.resource_config_hex.is_some() || args.resource_apks.is_some() || args.resource_package_map.is_some() || args.code_address.is_some() || args.dex_method_query.is_some() || args.dex_start.is_some() || args.dex_method_index.is_some() || args.dex_entry.is_some() || args.dex_batch_from.is_some() || args.ipa_component.is_some() || args.dependencies_only { return Err("Binary inspection options are not supported by inspect_javascript.".into()); }
            let path = workspace.resolve(&args.path)?;
            let output = crate::rea::javascript::inspect_symbol(&path, &workspace.display(&path), args.js_symbol.as_deref())?;
            js_modules::annotate(&workspace, &path, output)
        },
        Action::ApplyPatch { patch } => apply_patch(&workspace, patch),
        Action::ExecCommand(args) => exec_command(&workspace, args),
        Action::WriteStdin => Err("write_stdin is not available: exec_command runs each command to completion. Run the command again with all of its input.".to_owned()),
        Action::UpdatePlan(plan) => Ok(format!("Plan updated.\n{}", plan_text(plan))),
    }
}

const MAX_COMMAND_OUTPUT: usize = 40_000;
const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// One line per step: `[x] done`, `[>] in progress`, `[ ] pending`.
pub fn plan_text(plan: &Value) -> String {
    let steps = plan.get("plan").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = String::new();
    if let Some(note) = plan.get("explanation").and_then(Value::as_str) {
        let _ = writeln!(out, "{note}");
    }
    for step in steps {
        let text = step.get("step").and_then(Value::as_str).unwrap_or_default();
        let mark = match step.get("status").and_then(Value::as_str) {
            Some("completed") => "[x]",
            Some("in_progress") => "[>]",
            _ => "[ ]",
        };
        let _ = writeln!(out, "{mark} {text}");
    }
    out.trim_end().to_owned()
}

fn shell_command(cmd: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("powershell.exe");
        command
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", cmd])
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", cmd]);
        command
    }
}

fn exec_command(workspace: &Workspace, args: &ExecArgs) -> ToolResult<String> {
    use std::process::Stdio;
    if args.cmd.trim().is_empty() {
        return Err("exec_command needs a non-empty cmd.".to_owned());
    }
    let workdir = match args.workdir.as_deref() {
        Some(dir) if !dir.trim().is_empty() => workspace.resolve_existing_dir(dir)?,
        _ => workspace.root.clone(),
    };
    let timeout = args.timeout_ms.map(Duration::from_millis).unwrap_or(DEFAULT_COMMAND_TIMEOUT)
        .min(Duration::from_secs(600));
    let mut child = shell_command(&args.cmd)
        .current_dir(&workdir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start the command: {error}"))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stdout.as_mut() { let _ = pipe.read_to_end(&mut buffer); }
        buffer
    });
    let err = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stderr.as_mut() { let _ = pipe.read_to_end(&mut buffer); }
        buffer
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break Some(status);
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let mut text = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
    let errors = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
    if !errors.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') { text.push('\n'); }
        text.push_str(&errors);
    }
    if text.len() > MAX_COMMAND_OUTPUT {
        let cut = text.floor_char_boundary(MAX_COMMAND_OUTPUT);
        text.truncate(cut);
        text.push_str("\n… truncated");
    }
    let elapsed = started.elapsed().as_secs_f32();
    Ok(match status {
        Some(status) => format!(
            "Exit code: {}\nWall time: {elapsed:.1} s\nOutput:\n{}",
            status.code().map_or_else(|| "terminated".to_owned(), |code| code.to_string()),
            text.trim_end()
        ),
        None => format!(
            "Command timed out after {:.0} s and was stopped.\nOutput:\n{}",
            timeout.as_secs_f32(),
            text.trim_end()
        ),
    })
}

#[path = "rea_js_modules.rs"]
mod js_modules;
#[path = "rea_mac_bundle.rs"]
mod mac_bundle;
#[path = "rea_overlay_snapshot.rs"]
mod overlay_snapshot;
#[path = "rea_desktop_entry.rs"]
mod desktop_entry;

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new(root: &Path) -> ToolResult<Self> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("Cannot open workspace: {error}"))?;
        if !root.is_dir() {
            return Err("The selected workspace is not a folder.".to_owned());
        }
        Ok(Self { root })
    }

    fn resolve(&self, requested: &str) -> ToolResult<PathBuf> {
        let normalized = requested.replace('\\', "/");
        let relative = match normalized.as_str() {
            "/workspace" => "",
            text if text.starts_with("/workspace/") => &text["/workspace/".len()..],
            text if text.starts_with('/') => {
                return Err("Use a relative path or a path under /workspace.".to_owned());
            }
            text => text,
        };
        let mut target = self.root.clone();
        for part in relative.split('/') {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." || part.eq_ignore_ascii_case(".git") || invalid_path_component(part) {
                return Err(format!("Path is outside the local tool scope: {requested}"));
            }
            target.push(part);
            match target.symlink_metadata() {
                Ok(metadata) if is_redirect(&metadata) => {
                    return Err(format!(
                        "Linked or redirected paths are unsupported: {requested}"
                    ));
                }
                Ok(_) => {
                    let actual = target
                        .canonicalize()
                        .map_err(|error| format!("{requested}: {error}"))?;
                    if actual.strip_prefix(&self.root).map_or(true, |relative| {
                        relative.iter().any(|part| {
                            part.to_str()
                                .is_some_and(|part| part.eq_ignore_ascii_case(".git"))
                        })
                    }) {
                        return Err(format!("Path leaves the workspace: {requested}"));
                    }
                    // Canonical casing is required when detecting aliases in multi-file patches.
                    target = actual;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{requested}: {error}")),
            }
        }
        Ok(target)
    }

    fn resolve_existing_dir(&self, requested: &str) -> ToolResult<PathBuf> {
        let path = self.resolve(requested)?;
        if path.is_dir() {
            Ok(path)
        } else {
            Err(format!("workdir is not a folder in this project: {requested}"))
        }
    }

    fn display(&self, path: &Path) -> String {
        let relative = path
            .strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if relative.is_empty() {
            "/workspace".to_owned()
        } else {
            format!("/workspace/{relative}")
        }
    }
}

fn invalid_path_component(part: &str) -> bool {
    if part.ends_with([' ', '.'])
        || part
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, ':' | '<' | '>' | '"' | '|' | '*' | '?'))
    {
        return true;
    }
    let base = part
        .split('.')
        .next()
        .unwrap_or(part)
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn is_redirect(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn read_paths(workspace: &Workspace, args: &ReadArgs) -> ToolResult<String> {
    if args.paths.is_empty() || args.paths.len() > MAX_CALLS {
        return Err(format!("read requires 1–{MAX_CALLS} paths."));
    }
    checked_range(args.start_line, args.end_line)?;
    let limit = args.max_bytes.unwrap_or(MAX_READ);
    if !(1..=MAX_READ).contains(&limit) {
        return Err(format!("max_bytes must be between 1 and {MAX_READ}."));
    }
    let mut output = String::new();
    let mut successes = 0;
    let deadline = Instant::now() + Duration::from_secs(4);
    for requested in &args.paths {
        let (path, start, end) = path_range(requested, args.start_line, args.end_line);
        let targets = match resolve_read_targets(workspace, path, deadline) {
            Ok(paths) => paths,
            Err(error) => {
                let _ = writeln!(output, "--- {path} — ERROR ---\n{error}\n");
                continue;
            }
        };
        for target in targets {
            if output.len() >= MAX_READ || Instant::now() >= deadline {
                return Ok(with_notice(output, "(read output or time limit reached)"));
            }
            let file_limit = limit.min(MAX_READ - output.len());
            match read_one(workspace, &target, start, end, file_limit) {
                Ok(text) => {
                    successes += 1;
                    let _ = writeln!(output, "{text}\n");
                }
                Err(error) => {
                    let name = workspace.display(&target);
                    let _ = writeln!(output, "--- {name} — ERROR ---\n{error}\n");
                }
            }
        }
    }
    if output.len() > MAX_READ {
        output.truncate(output.floor_char_boundary(MAX_READ));
    }
    if successes == 0 {
        Err(output.trim_end().to_owned())
    } else {
        Ok(output.trim_end().to_owned())
    }
}

fn checked_range(start: Option<usize>, end: Option<usize>) -> ToolResult<()> {
    if start == Some(0) || end == Some(0) || end.is_some_and(|last| last < start.unwrap_or(1)) {
        return Err(
            "Read line ranges are 1-based and must end at or after their start.".to_owned(),
        );
    }
    Ok(())
}

fn path_range(
    path: &str,
    start: Option<usize>,
    end: Option<usize>,
) -> (&str, Option<usize>, Option<usize>) {
    if let Some((base, suffix)) = path.rsplit_once(':') {
        if let Some((first, last)) = suffix.split_once('-') {
            if let (Ok(first), Ok(last)) = (first.parse(), last.parse()) {
                return (base, Some(first), Some(last));
            }
        } else if let Ok(number) = suffix.parse() {
            return (base, Some(number), Some(number));
        }
    }
    (path, start, end)
}

fn resolve_read_targets(
    workspace: &Workspace,
    path: &str,
    deadline: Instant,
) -> ToolResult<Vec<PathBuf>> {
    if !path.contains(['*', '?']) {
        return Ok(vec![workspace.resolve(path)?]);
    }
    let path = path.replace('\\', "/");
    let path = path.strip_prefix("/workspace/").unwrap_or(&path);
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.starts_with('/') || path.split('/').any(|part| part == "..") {
        return Err("Glob paths must stay under /workspace.".to_owned());
    }
    let matcher = compile_glob(path)?;
    let mut results = Vec::new();
    walk(&workspace.root, &[], deadline, |candidate, _| {
        if matcher.is_match(
            workspace
                .display(candidate)
                .trim_start_matches("/workspace/"),
        ) {
            results.push(candidate.to_owned());
        }
        results.len() < MAX_CALLS
    });
    if results.is_empty() {
        Err("No paths matched the glob.".to_owned())
    } else {
        Ok(results)
    }
}

fn read_one(
    workspace: &Workspace,
    path: &Path,
    start: Option<usize>,
    end: Option<usize>,
    limit: usize,
) -> ToolResult<String> {
    checked_range(start, end)?;
    let display = workspace.display(path);
    let path = workspace.resolve(&display)?;
    let metadata = path.metadata().map_err(|error| error.to_string())?;
    if metadata.is_dir() {
        let entries = dir_entries(&path, MAX_SCANNED);
        let mut output = format!("--- {display} — directory ---\n");
        for (entry, metadata) in entries {
            let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let marker = if metadata.is_dir() { "/" } else { "" };
            let _ = writeln!(output, "{name}{marker}");
            if output.len() >= limit {
                output.truncate(output.floor_char_boundary(limit));
                return Ok(with_notice(output, "(directory listing truncated)"));
            }
        }
        return Ok(output);
    }
    if !metadata.is_file() {
        return Err("Path is not a regular file or folder.".to_owned());
    }
    let mut output = format!("--- {display} — {} bytes ---\n", metadata.len());
    if metadata.len() > MAX_SOURCE as u64 {
        return Ok(with_notice(output, "(large file omitted)"));
    }
    let Some(text) = read_source(&path, MAX_SOURCE)? else {
        return Ok(with_notice(output, "(non-UTF-8 or binary file omitted)"));
    };
    let first = start.unwrap_or(1);
    let last = end.unwrap_or(usize::MAX);
    for (index, line) in text.lines().enumerate().skip(first - 1) {
        let line_number = index + 1;
        if line_number > last {
            break;
        }
        let _ = writeln!(output, "{line_number}\t{line}");
        if output.len() >= limit {
            output.truncate(output.floor_char_boundary(limit));
            return Ok(with_notice(output, "(file output truncated)"));
        }
    }
    Ok(output)
}

fn read_source(path: &Path, limit: usize) -> ToolResult<Option<String>> {
    let file = File::open(path).map_err(|error| format!("Could not read file: {error}"))?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read file: {error}"))?;
    if bytes.len() > limit || bytes.contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes).ok())
}

fn with_notice(mut text: String, notice: &str) -> String {
    let _ = write!(text, "\n{notice}");
    text
}

fn find(workspace: &Workspace, args: &FindArgs) -> ToolResult<String> {
    if args.query.trim().is_empty() || args.query.len() > 1000 {
        return Err("find requires a nonempty query of at most 1,000 bytes.".to_owned());
    }
    if args.regex && args.mode != FindMode::Content {
        return Err("regex=true is only valid with mode=content.".to_owned());
    }
    let limit = args.max_results.unwrap_or(50);
    if !(1..=500).contains(&limit) {
        return Err("max_results must be between 1 and 500.".to_owned());
    }
    let query = if args.regex {
        args.query.clone()
    } else {
        regex::escape(&args.query)
    };
    let query = RegexBuilder::new(&query)
        .case_insensitive(!args.case_sensitive)
        .size_limit(512 * 1024)
        .build()
        .map_err(|error| format!("Invalid find regex: {error}"))?;
    let filter = args.include.as_deref().map(compile_glob).transpose()?;
    let excludes: Vec<&str> = args.exclude.as_ref().map_or_else(
        || DEFAULT_EXCLUDES.to_vec(),
        |values| values.iter().map(String::as_str).collect(),
    );
    if excludes.len() > 50
        || excludes.iter().any(|pattern| {
            pattern.is_empty()
                || pattern.len() > 100
                || pattern.contains(['/', '\\'])
                || pattern.trim_end_matches('*').contains('*')
                || pattern.ends_with("**")
        })
    {
        return Err(
            "exclude accepts up to 50 folder names or prefixes ending with one * character."
                .to_owned(),
        );
    }
    let start = workspace.resolve(args.path.as_deref().unwrap_or("/workspace"))?;
    let metadata = start
        .metadata()
        .map_err(|error| format!("Could not open search path: {error}"))?;
    let mut hits = Vec::new();
    let mut count = 0;
    let mut visit = |path: &Path, metadata: &fs::Metadata| {
        if !metadata.is_file() {
            return true;
        }
        count += 1;
        let display = workspace.display(path);
        let relative = display.trim_start_matches("/workspace/");
        if filter
            .as_ref()
            .is_some_and(|pattern| !pattern.is_match(relative))
        {
            return true;
        }
        match args.mode {
            FindMode::Name => {
                if query.is_match(
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(relative),
                ) {
                    hits.push(display);
                }
            }
            FindMode::Content if metadata.len() <= MAX_SEARCH_SOURCE as u64 => {
                if let Ok(path) = workspace.resolve(&display)
                    && let Ok(Some(content)) = read_source(&path, MAX_SEARCH_SOURCE)
                {
                    for (index, line) in content.lines().enumerate() {
                        if query.is_match(line) {
                            let excerpt = &line[..line.floor_char_boundary(240)];
                            hits.push(format!("{}:{}: {excerpt}", display, index + 1));
                            if hits.len() >= limit {
                                break;
                            }
                        }
                    }
                }
            }
            FindMode::Content => {}
        }
        hits.len() < limit
    };
    let completed = if metadata.is_file() {
        visit(&start, &metadata)
    } else if metadata.is_dir() {
        walk(
            &start,
            &excludes,
            Instant::now() + Duration::from_secs(4),
            visit,
        )
    } else {
        return Err("Search path is not a regular file or folder.".to_owned());
    };
    let mut result = if hits.is_empty() {
        "No matches".to_owned()
    } else {
        format!("{} matches\n{}", hits.len(), hits.join("\n"))
    };
    result.truncate(result.floor_char_boundary(MAX_READ));
    let _ = write!(
        result,
        "\n\nfiles_scanned: {count}\nresults_returned: {}",
        hits.len()
    );
    if !completed {
        result.push_str("\n(search scan, time or result limit reached)");
    }
    Ok(result)
}

fn compile_glob(pattern: &str) -> ToolResult<Regex> {
    if pattern.len() > 200 || pattern.is_empty() {
        return Err("Glob patterns must contain between 1 and 200 bytes.".to_owned());
    }
    let mut chars = pattern.chars().peekable();
    let mut regex = String::from("^");
    while let Some(ch) = chars.next() {
        match ch {
            '*' if chars.next_if_eq(&'*').is_some() => {
                if chars.next_if_eq(&'/').is_some() {
                    regex.push_str("(?:.*/)?");
                } else {
                    regex.push_str(".*");
                }
            }
            '*' => regex.push_str("[^/]*"),
            '?' => regex.push_str("[^/]"),
            '\\' => regex.push('/'),
            ch => regex.push_str(&regex::escape(&ch.to_string())),
        }
    }
    regex.push('$');
    Regex::new(&regex).map_err(|error| format!("Invalid glob: {error}"))
}

fn dir_entries(dir: &Path, limit: usize) -> Vec<(PathBuf, fs::Metadata)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = entries
        .take(limit)
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name = name.to_str()?;
            if name.eq_ignore_ascii_case(".git") || invalid_path_component(name) {
                return None;
            }
            let path = entry.path();
            let metadata = path.symlink_metadata().ok()?;
            if is_redirect(&metadata) {
                None
            } else {
                Some((path, metadata))
            }
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn walk(
    start: &Path,
    excludes: &[&str],
    deadline: Instant,
    mut visit: impl FnMut(&Path, &fs::Metadata) -> bool,
) -> bool {
    let mut folders = vec![start.to_owned()];
    let mut scanned = 0;
    while let Some(dir) = folders.pop() {
        if Instant::now() >= deadline || scanned >= MAX_SCANNED {
            return false;
        }
        for (path, metadata) in dir_entries(&dir, MAX_SCANNED - scanned) {
            if Instant::now() >= deadline || scanned >= MAX_SCANNED {
                return false;
            }
            scanned += 1;
            if metadata.is_dir() {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if excludes.iter().any(|pattern| {
                    pattern
                        .strip_suffix('*')
                        .map_or(name == *pattern, |prefix| name.starts_with(prefix))
                }) {
                    continue;
                }
                folders.push(path.clone());
            }
            if !visit(&path, &metadata) {
                return false;
            }
        }
    }
    scanned < MAX_SCANNED
}

#[derive(Default)]
struct Chunk<'a> {
    after: Option<&'a str>,
    eof: bool,
    old: Vec<&'a str>,
    new: Vec<(&'a str, Option<usize>)>,
}

enum Hunk<'a> {
    Add(&'a str, String),
    Delete(&'a str),
    Update(&'a str, Option<&'a str>, Vec<Chunk<'a>>),
}

const BEGIN_PATCH: &str = "*** Begin Patch";
const END_PATCH: &str = "*** End Patch";
const END_FILE: &str = "*** End of File";

fn parse_patch(patch: &str) -> ToolResult<Vec<Hunk<'_>>> {
    let patch = patch.trim();
    if patch.len() > MAX_TOOL_JSON || patch.as_bytes().contains(&0) {
        return Err("Patch exceeds the size limit or contains a NUL byte.".to_owned());
    }
    let mut lines = patch.lines().peekable();
    if lines.next() != Some(BEGIN_PATCH) {
        return Err("Patch must begin with *** Begin Patch.".to_owned());
    }
    let mut hunks = Vec::new();
    while let Some(line) = lines.next() {
        let directive = line.trim_end();
        if directive == END_PATCH && lines.next().is_none() && !hunks.is_empty() {
            return Ok(hunks);
        }
        if hunks.len() >= MAX_PATCH_FILES {
            return Err(format!(
                "A patch may touch at most {MAX_PATCH_FILES} files."
            ));
        }
        if let Some(path) = directive.strip_prefix("*** Add File: ") {
            let mut content = String::new();
            while let Some(added) = lines.peek().and_then(|line| line.strip_prefix('+')) {
                let _ = writeln!(content, "{added}");
                lines.next();
            }
            hunks.push(Hunk::Add(path, content));
        } else if let Some(path) = directive.strip_prefix("*** Delete File: ") {
            hunks.push(Hunk::Delete(path));
        } else if let Some(path) = directive.strip_prefix("*** Update File: ") {
            let target = lines
                .peek()
                .and_then(|line| line.strip_prefix("*** Move to: "))
                .map(str::trim_end);
            if target.is_some() {
                lines.next();
            }
            let mut update = Vec::new();
            let mut chunk = Chunk::default();
            while let Some(&raw) = lines.peek() {
                let marker = raw.trim_end();
                if marker.starts_with("*** ") && marker != END_FILE {
                    break;
                }
                lines.next();
                if marker == "@@" || marker.starts_with("@@ ") {
                    push_chunk(&mut update, std::mem::take(&mut chunk));
                    chunk.after = marker.strip_prefix("@@ ");
                } else if marker == END_FILE {
                    if chunk.eof || (chunk.old.is_empty() && chunk.new.is_empty()) {
                        return Err(format!("Unexpected {END_FILE} in {path}."));
                    }
                    chunk.eof = true;
                } else if chunk.eof {
                    return Err(format!(
                        "Expected a new @@ section after {END_FILE} in {path}."
                    ));
                } else if let Some(added) = raw.strip_prefix('+') {
                    chunk.new.push((added, None));
                } else if let Some(removed) = raw.strip_prefix('-') {
                    chunk.old.push(removed);
                } else if let Some(context) = raw
                    .strip_prefix(' ')
                    .or_else(|| raw.is_empty().then_some(""))
                {
                    chunk.new.push((context, Some(chunk.old.len())));
                    chunk.old.push(context);
                } else {
                    return Err(format!("Expected a context, + or - line in {path}."));
                }
            }
            push_chunk(&mut update, chunk);
            if update.is_empty() && target.is_none() {
                return Err(format!("No update lines for {path}."));
            }
            hunks.push(Hunk::Update(path, target, update));
        } else {
            return Err(format!("Invalid patch header: {directive}"));
        }
    }
    Err("Patch must end with *** End Patch.".to_owned())
}

fn push_chunk<'a>(update: &mut Vec<Chunk<'a>>, chunk: Chunk<'a>) {
    if !chunk.old.is_empty() || !chunk.new.is_empty() {
        update.push(chunk);
    }
}

struct TextLine<'a> {
    text: &'a str,
    ending: &'a str,
}

fn split_text(source: &str) -> Vec<TextLine<'_>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut iter = source.bytes().enumerate().peekable();
    while let Some((offset, byte)) = iter.next() {
        if byte != b'\r' && byte != b'\n' {
            continue;
        }
        let width = if byte == b'\r' && iter.peek().is_some_and(|(_, next)| *next == b'\n') {
            iter.next();
            2
        } else {
            1
        };
        let end = offset + width;
        lines.push(TextLine {
            text: &source[start..offset],
            ending: &source[offset..end],
        });
        start = end;
    }
    if start < source.len() {
        lines.push(TextLine {
            text: &source[start..],
            ending: "",
        });
    }
    lines
}

fn read_existing(path: &Path) -> ToolResult<String> {
    read_source(path, MAX_SOURCE)?
        .ok_or_else(|| "Patch targets must be UTF-8 text smaller than 8 MiB.".to_owned())
}

fn update_text(source: &str, chunks: &[Chunk<'_>]) -> ToolResult<String> {
    if chunks.is_empty() {
        return Ok(source.to_owned());
    }
    let original = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = split_text(original);
    let preferred = lines
        .iter()
        .find(|line| !line.ending.is_empty())
        .map_or("\n", |line| line.ending);
    let mut cursor = 0;
    let mut edits = Vec::new();
    for chunk in chunks {
        if let Some(anchor) = chunk.after {
            cursor = lines
                .iter()
                .enumerate()
                .skip(cursor)
                .find(|(_, row)| row.text == anchor)
                .map(|(index, _)| index + 1)
                .ok_or_else(|| format!("Context line not found: {anchor}"))?;
        }
        let from = if chunk.old.is_empty() && chunk.after.is_none() {
            lines.len()
        } else if chunk.old.is_empty() {
            cursor
        } else {
            find_sequence(&lines, &chunk.old, cursor, chunk.eof).ok_or_else(|| {
                format!(
                    "Expected patch lines were not found, starting with: {}",
                    chunk.old[0]
                )
            })?
        };
        let end = from + chunk.old.len();
        let insert: Vec<_> = chunk
            .new
            .iter()
            .map(|(text, previous)| TextLine {
                text: previous.map_or(text, |index| lines[from + index].text),
                ending: previous.map_or(preferred, |index| lines[from + index].ending),
            })
            .collect();
        edits.push((from, end, insert));
        cursor = end;
    }
    for (from, end, replacement) in edits.into_iter().rev() {
        lines.splice(from..end, replacement);
    }
    let mut output = if original.len() == source.len() {
        String::new()
    } else {
        String::from('\u{feff}')
    };
    for line in lines {
        output.push_str(line.text);
        output.push_str(if line.ending.is_empty() {
            preferred
        } else {
            line.ending
        });
    }
    Ok(output)
}

fn find_sequence(
    lines: &[TextLine<'_>],
    expected: &[&str],
    cursor: usize,
    eof: bool,
) -> Option<usize> {
    let last = lines.len().checked_sub(expected.len())?;
    if cursor > last {
        return None;
    }
    let first = if eof { last } else { cursor };
    // KMP bounds the cost even when source and patch contain highly repetitive lines.
    let mut prefixes = vec![0; expected.len()];
    let mut matched = 0;
    for index in 1..expected.len() {
        while matched > 0 && expected[index] != expected[matched] {
            matched = prefixes[matched - 1];
        }
        if expected[index] == expected[matched] {
            matched += 1;
        }
        prefixes[index] = matched;
    }
    matched = 0;
    for (index, line) in lines.iter().enumerate().skip(first) {
        while matched > 0 && line.text != expected[matched] {
            matched = prefixes[matched - 1];
        }
        if line.text == expected[matched] {
            matched += 1;
        }
        if matched == expected.len() {
            return Some(index + 1 - matched);
        }
    }
    None
}

struct Change {
    original: Option<String>,
    updated: Option<String>,
    permissions: Option<fs::Permissions>,
}

fn apply_patch(workspace: &Workspace, patch: &str) -> ToolResult<String> {
    let hunks = parse_patch(patch)?;
    let mut changes = BTreeMap::new();
    let mut targets = HashSet::new();
    for hunk in hunks {
        match hunk {
            Hunk::Add(name, updated) => {
                let target = patch_target(workspace, name, &mut targets)?;
                must_not_exist(&target)?;
                changes.insert(
                    target,
                    Change {
                        original: None,
                        updated: Some(updated),
                        permissions: None,
                    },
                );
            }
            Hunk::Delete(name) => {
                let target = patch_target(workspace, name, &mut targets)?;
                let (source, permissions) = patch_source(&target)?;
                changes.insert(
                    target,
                    Change {
                        original: Some(source),
                        updated: None,
                        permissions: Some(permissions),
                    },
                );
            }
            Hunk::Update(name, move_to, chunks) => {
                let target = patch_target(workspace, name, &mut targets)?;
                let (source, permissions) = patch_source(&target)?;
                let updated =
                    update_text(&source, &chunks).map_err(|error| format!("{name}: {error}"))?;
                if let Some(destination) = move_to {
                    let destination = patch_target(workspace, destination, &mut targets)?;
                    must_not_exist(&destination)?;
                    changes.insert(
                        destination,
                        Change {
                            original: None,
                            updated: Some(updated),
                            permissions: Some(permissions.clone()),
                        },
                    );
                    changes.insert(
                        target,
                        Change {
                            original: Some(source),
                            updated: None,
                            permissions: Some(permissions),
                        },
                    );
                } else {
                    changes.insert(
                        target,
                        Change {
                            original: Some(source),
                            updated: Some(updated),
                            permissions: Some(permissions),
                        },
                    );
                }
            }
        }
    }
    commit_patch(workspace, &changes)?;
    let mut result = String::from("Success. Changes applied:\n");
    for (path, change) in changes {
        let marker = match (change.original.is_some(), change.updated.is_some()) {
            (true, true) => 'M',
            (true, false) => 'D',
            (false, _) => 'A',
        };
        let _ = writeln!(result, "{marker} {}", workspace.display(&path));
    }
    Ok(result.trim_end().to_owned())
}

fn patch_target(
    workspace: &Workspace,
    name: &str,
    targets: &mut HashSet<String>,
) -> ToolResult<PathBuf> {
    let path = workspace.resolve(name)?;
    if path == workspace.root {
        return Err("The workspace root is a folder and cannot be patched.".to_owned());
    }
    let key = workspace.display(&path);
    let key = if cfg!(windows) {
        key.to_lowercase()
    } else {
        key
    };
    if !targets.insert(key) {
        return Err(format!("A patch cannot touch the same path twice: {name}"));
    }
    Ok(path)
}

fn patch_source(path: &Path) -> ToolResult<(String, fs::Permissions)> {
    let metadata = path
        .symlink_metadata()
        .map_err(|error| format!("Patch source does not exist: {error}"))?;
    if !metadata.is_file() || is_redirect(&metadata) {
        return Err("Patch source must be an existing regular file.".to_owned());
    }
    if metadata.permissions().readonly() {
        return Err("Patch source is read-only.".to_owned());
    }
    Ok((read_existing(path)?, metadata.permissions()))
}

fn must_not_exist(path: &Path) -> ToolResult<()> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
        Ok(_) => Err("The add or move destination already exists.".to_owned()),
    }
}

fn commit_patch(workspace: &Workspace, changes: &BTreeMap<PathBuf, Change>) -> ToolResult<()> {
    let mut committed: Vec<(&Path, &Change)> = Vec::new();
    let mut directories = Vec::new();
    // Validate every edit first. Write destinations before deleting move sources.
    for (path, change) in changes
        .iter()
        .filter(|(_, change)| change.updated.is_some())
        .chain(
            changes
                .iter()
                .filter(|(_, change)| change.updated.is_none()),
        )
    {
        let result = write_change(
            workspace,
            path,
            change.original.as_deref(),
            change.updated.as_deref(),
            change.permissions.as_ref(),
            &mut directories,
        );
        if let Err(error) = result {
            let mut rollback_errors = Vec::new();
            for (path, change) in committed.into_iter().rev() {
                if let Err(error) = write_change(
                    workspace,
                    path,
                    change.updated.as_deref(),
                    change.original.as_deref(),
                    change.permissions.as_ref(),
                    &mut directories,
                ) {
                    rollback_errors.push(format!("{}: {error}", workspace.display(path)));
                }
            }
            for directory in directories.iter().rev() {
                let _ = fs::remove_dir(directory);
            }
            let mut message = format!("Patch failed for {}: {error}", workspace.display(path));
            if !rollback_errors.is_empty() {
                let _ = write!(
                    message,
                    "\nCould not restore: {}",
                    rollback_errors.join("; ")
                );
            }
            return Err(message);
        }
        committed.push((path.as_path(), change));
    }
    Ok(())
}

fn write_change(
    workspace: &Workspace,
    path: &Path,
    expected: Option<&str>,
    next: Option<&str>,
    permissions: Option<&fs::Permissions>,
    directories: &mut Vec<PathBuf>,
) -> ToolResult<()> {
    let virtual_path = workspace.display(path);
    if workspace.resolve(&virtual_path)? != path {
        return Err("Patch target changed before it could be written.".to_owned());
    }
    match expected {
        Some(expected) if patch_source(path)?.0 != expected => {
            return Err("File changed after the patch was prepared. Read it again.".to_owned());
        }
        Some(_) => {}
        None => must_not_exist(path)?,
    }
    let Some(next) = next else {
        return fs::remove_file(path).map_err(|error| error.to_string());
    };
    let parent = path
        .parent()
        .ok_or_else(|| "Missing patch destination parent.".to_owned())?;
    create_patch_dirs(workspace, parent, directories)?;
    let mut file = NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    file.write_all(next.as_bytes())
        .map_err(|error| error.to_string())?;
    if let Some(permissions) = permissions {
        file.as_file()
            .set_permissions(permissions.clone())
            .map_err(|error| error.to_string())?;
    }
    file.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    let result = if expected.is_some() {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    };
    result.map(|_| ()).map_err(|error| error.to_string())
}

fn create_patch_dirs(
    workspace: &Workspace,
    parent: &Path,
    directories: &mut Vec<PathBuf>,
) -> ToolResult<()> {
    let mut parent = parent.to_owned();
    let mut missing = Vec::new();
    while !parent.is_dir() {
        if parent == workspace.root {
            return Err("Workspace folder disappeared.".to_owned());
        }
        missing.push(parent.clone());
        if !parent.pop() {
            return Err("Workspace folder disappeared.".to_owned());
        }
    }
    for dir in missing.into_iter().rev() {
        let virtual_path = workspace.display(&dir);
        if workspace.resolve(&virtual_path)? != dir {
            return Err("Patch folder changed before it could be written.".to_owned());
        }
        fs::create_dir(&dir).map_err(|error| error.to_string())?;
        directories.push(dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn action(name: &str, arguments: Value) -> Action {
        decode_action(name, arguments).unwrap()
    }

    #[test]
    fn android_shortcuts_generate_valid_actions_for_selected_files() {
        for name in ["My Notes.APK", "classes.Dex"] {
            let path = format!("/workspace/{name}");
            let draft = rea_insert_target("", &path);
            let shortcuts = rea_shortcuts(&draft);
            assert_eq!(shortcuts.len(), if name.ends_with("APK") { 2 } else { 1 });
            for command in shortcuts {
                let request = format!("{draft} {command}");
                assert!(rea_shortcuts(&request).is_empty());
                let Some(Action::InspectBinary(args)) = rea_initial_action(&request) else { panic!("missing action") };
                assert_eq!(args.path, path);
                assert_eq!(args.overlay_snapshot, *command == "/overlays");
                assert_eq!(args.dex_method_query.as_deref(), (*command == "/method *").then_some("*"));
            }
        }
        assert_eq!(rea_shortcuts(r#"@rea "/workspace/my.apk/Notes.exe""#), &["/dependencies"]);
    }

    #[test]
    fn rea_class_results_put_entry_methods_ahead_of_generated_names() {
        let report = json!({"path":"/workspace/notes.dex","dex_method_query":"class:notes.Main",
            "search":{"matches":[
                {"method_index":21,"name":"lambda$0","class":"Lnotes/Main;","has_code":true},
                {"method_index":22,"name":"save","class":"Lnotes/Main;","has_code":true},
                {"method_index":23,"name":"onCreate","class":"Lnotes/Main;","has_code":true,
                 "prototype":{"parameters":["Landroid/os/Bundle;"]}}
            ]}});
        let choices = method_choices("inspect_binary", &report.to_string());
        assert_eq!(choices[0].label, "Main.onCreate(Bundle)");
        assert!(choices[0].command.ends_with("/dex 23 "));
        assert_eq!(choices[1].label, "Main.save");
        assert_eq!(choices[2].label, "Main.lambda$0");
    }

    #[test]
    fn rea_picker_stays_in_project_and_returns_virtual_paths() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("apps")).unwrap();
        std::fs::create_dir(root.path().join(".git")).unwrap();
        std::fs::write(root.path().join("apps/my app.apk"), b"MZtest").unwrap();
        let listing = rea_files(root.path(), "/workspace", "", "").unwrap();
        assert_eq!(listing["entries"].as_array().unwrap().len(), 1);
        assert_eq!(listing["entries"][0]["path"], "/workspace/apps");
        let child = rea_files(root.path(), "/workspace/apps", "", "").unwrap();
        assert_eq!(child["parent"], "/workspace");
        assert_eq!(child["entries"][0]["path"], "/workspace/apps/my app.apk");
        assert_eq!(rea_target(root.path(), &root.path().join("apps/my app.apk")).unwrap(), "/workspace/apps/my app.apk");
        assert!(rea_files(root.path(), "/workspace/../", "", "").is_err());
        assert!(rea_files(root.path(), "/workspace/.git", "", "").is_err());
    }

    #[test]
    fn rea_suggestions_only_for_fresh_picker_targets() {
        let draft = rea_insert_target("", "/workspace/My Notes.apk");
        assert!(rea_target_only(&draft));
        for suffix in [" /metodo save", " /js token", " my question", " \"/workspace/b.apk\""] {
            assert!(!rea_target_only(&format!("{draft}{suffix}")));
        }
        assert!(!rea_target_only("@rea "));
        assert!(!rea_target_only(&rea_insert_target("notes", "/workspace/a.exe")));
    }

    #[test]
    fn apk_locale_command_normalizes_language_and_country() {
        let request = r#"@rea "/workspace/My Notes.apk" /locale ES-ec"#;
        let Some(Action::InspectBinary(args)) = rea_initial_action(request) else { panic!("missing APK action") };
        assert_eq!(args.resource_config_hex.as_deref(), Some("0000000065734543"));
        assert_eq!(rea_locale("es").as_deref(), Some("0000000065730000"));
        for invalid in ["es-", "e-EC", "es-419", "es-EC-x", "es-1a"] {
            assert!(rea_locale(invalid).is_none());
        }
    }

    #[test]
    fn rea_platform_filters_preserve_directories_and_special_names() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("folder")).unwrap();
        for file in ["Notes.APK", "package.json", "other.json", "Notes", "Info.plist", "prefs.plist", "app.exe"] {
            fs::write(root.path().join(file), []).unwrap();
        }
        for (filter, names) in [
            ("Android", vec!["folder", "Notes.APK"]),
            ("JavaScript / TypeScript", vec!["folder", "package.json"]),
            ("Linux", vec!["folder", "Notes"]),
            ("macOS", vec!["folder", "Info.plist", "Notes"]),
            ("Windows", vec!["folder", "app.exe"]),
        ] {
            let data = rea_files(root.path(), "/workspace", "", filter).unwrap();
            let actual = data["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect::<Vec<_>>();
            assert_eq!(actual, names);
        }
        assert!(rea_files(root.path(), "/workspace", "", "unknown").is_err());
    }

    #[test]
    fn rea_help_matches_picker_formats_in_both_languages() {
        let root = tempfile::tempdir().unwrap();
        for &(format, _) in REA_FILTERS {
            let hint = rea_format_hint(format);
            assert_ne!(hint, rea_format_hint(""));
            assert!(hint.iter().all(|text| !text.is_empty()));
            let list = rea_files(root.path(), "/workspace", "", format).unwrap();
            assert_eq!(list["hint"], serde_json::json!(hint));
        }
    }

    #[test]
    fn rea_filters_before_limiting_mobile_results() {
        let root = tempfile::tempdir().unwrap();
        for i in 0..501 {
            fs::write(root.path().join(format!("Demo-{i:03}.APK")), []).unwrap();
        }
        let first = rea_files(root.path(), "/workspace", "", "").unwrap();
        assert_eq!(first["truncated"], true);
        let entries = first["entries"].as_array().unwrap();
        let missing = (0..501).map(|i| format!("Demo-{i:03}.APK"))
            .find(|name| !entries.iter().any(|item| item["name"] == *name)).unwrap();
        let filtered = rea_files(root.path(), "/workspace", &missing.to_lowercase(), "Android").unwrap();
        assert_eq!(filtered["truncated"], false);
        assert_eq!(filtered["entries"][0]["name"], missing);
        assert_eq!(filtered["entries"].as_array().unwrap().len(), 1);
        assert!(rea_target(root.path(), &root.path().join("../outside.apk")).is_err());
    }

    #[test]
    fn rea_reselection_drops_only_standalone_file_commands() {
        let target = r#"@rea "/workspace/old app.apk""#;
        for command in ["/method *", "/method save /page 42 classes2.dex", "/dex 17 classes.dex",
            "/dex 0", "/js page-token", "/addr 0x1040", "/overlays", "/runtime 1234",
            "/android-lookup emulator-5554 0 string/app_name"] {
            let draft = format!("{target} {command} ");
            assert_eq!(rea_command_target(&draft), Some(target));
            assert_eq!(rea_insert_target(&draft, "/workspace/old app.apk"), draft);
            assert_eq!(rea_insert_target(&draft, "/workspace/new.exe"), "@rea \"/workspace/new.exe\" ");
        }
        for text in ["explica el inicio", "/dex 17 explica", "/method save y sus llamadas", "/addr 0xff revisa esto"] {
            let draft = format!("{target} {text}");
            assert!(rea_command_target(&draft).is_none());
            assert!(rea_insert_target(&draft, "/workspace/new.exe").ends_with(text));
        }
    }

    #[test]
    fn rea_reselection_preserves_draft_and_replaces_a_single_target() {
        let first = rea_insert_target("Investiga el inicio", "/workspace/one app.exe");
        assert_eq!(first, "Investiga el inicio @rea \"/workspace/one app.exe\" ");
        let second = rea_insert_target(&format!("{first}y sus llamadas"), "/workspace/second.apk");
        assert_eq!(second, "Investiga el inicio @rea \"/workspace/second.apk\" y sus llamadas");
        assert!(matches!(rea_initial_action(&second), Some(Action::InspectBinary(args)) if args.path == "/workspace/second.apk"));
        assert_eq!(rea_insert_target("@rea revisa /workspace/old.exe, por favor", "/workspace/new.exe"),
            "@rea revisa \"/workspace/new.exe\", por favor");
        assert_eq!(rea_insert_target("@rea /workspace/a y /workspace/b", "/workspace/c"),
            "@rea /workspace/a y /workspace/b \"/workspace/c\" ");
    }

    #[test]
    fn rea_preinspection_requires_one_explicit_workspace_target() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("my app.exe"), b"MZexample").unwrap();
        let action = rea_initial_action(r#"@rea inspecciona "/workspace/my app.exe""#).unwrap();
        let result = execute(root.path(), &action, false).unwrap();
        assert!(result.contains("MZ"));
        assert!(rea_initial_action("@rea revisa la app").is_none());
        assert!(rea_initial_action("inspecciona /workspace/app.exe").is_none());
        assert!(rea_initial_action("@rea compara /workspace/a.exe y /workspace/b.exe").is_none());
        assert!(rea_initial_action("@rea /workspace/../secret.exe").is_some_and(|a| execute(root.path(), &a, false).is_err()));
        assert!(matches!(rea_initial_action("@rea /workspace/main.js"), Some(Action::InspectJavascript(_))));
    }

    #[test]
    fn consumes_only_complete_explicit_envelopes_and_preserves_markdown() {
        let source = concat!(
            "**Encontré una opción.**\n\n",
            "```json\n{\"name\":\"read\",\"arguments\":{\"paths\":[\"ignored\"]}}\n```\n\n",
            "```programming-with-anything-tool\n{\"name\":\"read\",\"arguments\":{\"paths\":[\"README.md\"]}}\n```\n",
            "<programming-with-anything-tool>{\"name\":\"read\",\"arguments\":{\"paths\":[\"README.md\"]}}</programming-with-anything-tool>\n",
            "```programming-with-anything-tool\n{\"name\":\"exec_command\",\"arguments\":{\"cmd\":\"echo no\"}}\n```\n",
            "Otro párrafo.\n",
            "```programming-with-anything-tool\n{\"name\":\"read\""
        );
        let parsed = parse_reply(source);
        assert_eq!(parsed.actions.len(), 2);
        assert_eq!(parsed.actions[0].name(), "read");
        assert_eq!(parsed.actions[1].name(), "exec_command");
        assert_eq!(parsed.diagnostics.len(), 1);
        assert!(parsed.markdown.starts_with("**Encontré una opción.**"));
        assert!(parsed.markdown.contains("```json"));
        assert!(parsed.markdown.ends_with("Otro párrafo."));
        assert!(!parsed.markdown.contains("programming-with-anything-tool"));
        assert!(!parsed.markdown.contains("echo no"));
    }

    #[test]
    fn read_and_find_follow_old_argument_names_and_virtual_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join("target")).unwrap();
        fs::write(root.join("src/example.rs"), "primera\nCafé\r\núltima\n").unwrap();
        fs::write(root.join("target/cache.rs"), "CAFÉ").unwrap();
        let read = action("read", json!({"paths":["/workspace/**/*.rs:2"]}));
        let read = execute(root, &read, false).unwrap();
        assert!(read.contains("2\tCafé"));
        assert!(!read.contains("primera"));
        let find = action(
            "find",
            json!({"path":"/workspace","query":"CAFÉ","regex":false,"mode":"content","include":"**/*.rs"}),
        );
        let found = execute(root, &find, false).unwrap();
        assert!(found.contains("/workspace/src/example.rs:2: Café"));
        assert!(!found.contains("cache.rs"));
        let listing = action("read", json!({"paths":["/workspace"]}));
        assert!(execute(root, &listing, false).unwrap().contains("src/"));
    }

    #[test]
    fn rejects_traversal_private_git_paths_and_absolute_native_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in [
            "../private.txt",
            "/workspace/../private.txt",
            "C:\\Windows\\test.txt",
            "/workspace/.git/config",
            "/workspace/NUL",
        ] {
            let read = action("read", json!({"paths":[path]}));
            assert!(execute(root, &read, false).is_err(), "path: {path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_even_if_they_appear_to_be_inside_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("real.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(root.join("real.txt"), root.join("linked.txt")).unwrap();
        let read = action("read", json!({"paths":["linked.txt"]}));
        assert!(execute(root, &read, false).is_err());
        let patch = action(
            "apply_patch",
            json!({"patch":"*** Begin Patch\n*** Delete File: linked.txt\n*** End Patch"}),
        );
        assert!(execute(root, &patch, true).is_err());
        assert!(root.join("real.txt").exists());
    }

    #[test]
    fn approved_patch_can_add_update_move_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("old.txt"), "\u{feff}inicio\r\nviejo\nfin\r\n").unwrap();
        fs::write(root.join("delete.txt"), "remove this\n").unwrap();
        let patch = action(
            "apply_patch",
            json!({"patch": concat!(
                "*** Begin Patch\n*** Update File: /workspace/old.txt\n*** Move to: lib/moved.txt\n@@ inicio\n-viejo\n+nuevo\n fin\n",
                "*** Add File: /workspace/new.txt\n+hola\n*** Delete File: /workspace/delete.txt\n*** End Patch"
            )}),
        );
        assert!(patch.requires_approval());
        assert!(execute(root, &patch, false).is_err());
        assert!(root.join("old.txt").is_file());
        assert!(!root.join("new.txt").exists());
        let result = execute(root, &patch, true).unwrap();
        assert!(result.contains("A /workspace/lib/moved.txt"));
        assert!(result.contains("D /workspace/old.txt"));
        assert_eq!(
            fs::read_to_string(root.join("lib/moved.txt")).unwrap(),
            "\u{feff}inicio\r\nnuevo\r\nfin\r\n"
        );
        assert_eq!(fs::read_to_string(root.join("new.txt")).unwrap(), "hola\n");
        assert!(!root.join("delete.txt").exists());
    }

    #[test]
    fn patch_validates_all_targets_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("old.txt"), "already changed\n").unwrap();
        let patch = action(
            "apply_patch",
            json!({"patch": concat!(
                "*** Begin Patch\n*** Add File: never.txt\n+new\n",
                "*** Update File: old.txt\n@@\n-before\n+after\n*** End Patch"
            )}),
        );
        assert!(execute(root, &patch, true).is_err());
        assert!(!root.join("never.txt").exists());
        assert_eq!(
            fs::read_to_string(root.join("old.txt")).unwrap(),
            "already changed\n"
        );
    }

    #[test]
    fn patch_rolls_back_completed_writes_if_a_later_destination_fails() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let patch = action(
            "apply_patch",
            json!({"patch": concat!(
                "*** Begin Patch\n*** Add File: fresh/parent\n+not a directory\n",
                "*** Add File: fresh/parent/file.txt\n+would fail\n*** End Patch"
            )}),
        );
        assert!(execute(root, &patch, true).is_err());
        assert!(!root.join("fresh").exists());
    }

    #[test]
    fn result_round_trips_markdown_and_newlines_as_json() {
        let content = "name\n```rust\nfn main() {}\n```";
        let rendered = format_result("read", content);
        let raw = rendered
            .strip_prefix("```programming-with-anything-result\n")
            .unwrap()
            .strip_suffix("\n```")
            .unwrap();
        assert!(raw.starts_with("{\"name\":\"read\",\"content\":"));
        assert_eq!(
            serde_json::from_str::<Value>(raw).unwrap(),
            json!({"name": "read", "content": content})
        );
    }
}

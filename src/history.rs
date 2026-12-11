use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

const LEGACY_UNGROUPED: &str = "legacy-ungrouped";
/// Data folder of the pre-rename Electron releases; read only to import old history.
const LEGACY_FOLDER: &str = "neuraflok";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Workspace {
    pub projects: Vec<Project>,
    pub settings: Settings,
    pub skills: Vec<Skill>,
    pub selected_project: Option<String>,
    pub selected_chat: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Skill {
    pub name: String,
    pub content: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub color: Option<String>,
    pub archived: bool,
    pub chats: Vec<Chat>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub messages: Vec<Message>,
    pub created_at: u64,
    pub updated_at: u64,
    pub phase: Phase,
    pub pending_prompt: Option<String>,
    pub pending_plan: bool,
    pub reviewed_results: Vec<String>,
    pub draft: String,
    pub pinned: bool,
    pub archived: bool,
    pub summary: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Draft,
    AwaitingResponse,
    AwaitingReview,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
    pub timestamp: u64,
    /// For an edit's result: the patch that was applied, to show what changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    System,
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Font {
    #[default]
    System,
    Sans,
    Serif,
    Mono,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Palette {
    pub background: String,
    pub sidebar: String,
    pub accent: String,
    pub contrast: u8,
}

impl Palette {
    fn new(background: &str, sidebar: &str, accent: &str, contrast: u8) -> Self {
        Self {
            background: background.into(),
            sidebar: sidebar.into(),
            accent: accent.into(),
            contrast,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub light: Palette,
    pub dark: Palette,
    pub font: Font,
    pub font_size: u8,
    pub translucent_sidebar: bool,
    pub language: String,
    pub instructions: String,
    pub follow_output: bool,
    pub mention_core: bool,
    pub read_only: bool,
    pub access: Access,
    /// Mobile access turns itself off after this many minutes without a phone
    /// using it; 0 keeps it on until it is stopped.
    pub mobile_idle_minutes: u32,
}

/// The composer access control: the same three choices as the Electron app.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Edits and commands run as soon as the reply is processed.
    Full,
    /// Every edit and command waits for Approve or Skip.
    #[default]
    Approval,
    /// Only reads and searches run; edits and commands are refused.
    ReadOnly,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            light: Palette::new("#f4f4f5", "#e9e9eb", "#52525b", 40),
            dark: Palette::new("#171717", "#111111", "#d4d4d8", 50),
            font: Font::System,
            font_size: 12,
            translucent_sidebar: true,
            language: String::new(),
            instructions: String::new(),
            follow_output: true,
            mention_core: true,
            read_only: false,
            access: Access::Approval,
            mobile_idle_minutes: 30,
        }
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().try_into().unwrap_or(u64::MAX)
        })
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct ImportReport {
    pub projects: usize,
    pub chats: usize,
    pub messages: usize,
    pub skills: usize,
    pub skipped: usize,
}

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    _lease: Arc<fs::File>,
}

impl Store {
    pub fn new(path: PathBuf) -> io::Result<Self> {
        let parent = parent_directory(&path);
        fs::create_dir_all(parent)?;
        let lease_path = path.with_extension("lock");
        let lease = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lease_path)?;
        lease.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::WouldBlock,
                "The Programming with anything workspace is already open",
            ),
            fs::TryLockError::Error(error) => error,
        })?;
        Ok(Self {
            path,
            _lease: Arc::new(lease),
        })
    }

    pub fn open_default() -> io::Result<Self> {
        let directory = data_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user data directory"))?;
        Self::new(directory.join("Programming-with-anything").join("native").join("workspace.json"))
    }

    pub fn legacy_dir() -> Option<PathBuf> {
        let directory = data_dir()?.join(LEGACY_FOLDER);
        directory.join("sessions").is_dir().then_some(directory)
    }

    pub fn load(&self) -> io::Result<Workspace> {
        let data = match fs::File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Workspace::default());
            }
            Err(error) => return Err(error),
        };
        serde_json::from_reader(BufReader::new(data)).map_err(invalid_data)
    }

    pub fn save(&self, workspace: &Workspace) -> io::Result<()> {
        let parent = parent_directory(&self.path);
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        {
            let mut buffer = BufWriter::new(temp.as_file_mut());
            serde_json::to_writer(&mut buffer, workspace).map_err(invalid_data)?;
            buffer.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }

    pub fn import_legacy(
        &self,
        workspace: &mut Workspace,
        directory: &Path,
    ) -> io::Result<ImportReport> {
        let mut next = workspace.clone();
        let mut report = ImportReport::default();
        let sessions = fs::read_dir(directory.join("sessions"))?;
        let catalog: Option<Vec<Value>> =
            read_optional_json(&directory.join("state/projects.json"))?;
        if next.settings == Settings::default()
            && let Some(config) = read_optional_json(&directory.join("config.json"))?
        {
            next.settings = legacy_settings(config);
        }
        import_legacy_skills(&directory.join("skills"), &mut next.skills, &mut report)?;

        let mut aliases = HashMap::new();
        for record in catalog.unwrap_or_default() {
            let Some(project) = legacy_project(&record) else {
                report.skipped += 1;
                continue;
            };
            let id = project.id.clone();
            let index = next
                .projects
                .iter()
                .position(|existing| existing.id == id || same_root(&existing.root, &project.root))
                .unwrap_or_else(|| {
                    next.projects.push(project);
                    report.projects += 1;
                    next.projects.len() - 1
                });
            aliases.insert(id, index);
        }
        let mut existing: HashSet<_> = next
            .projects
            .iter()
            .flat_map(|project| project.chats.iter().map(|chat| chat.id.clone()))
            .collect();
        let mut ordered = sessions.collect::<Result<Vec<_>, _>>()?;
        ordered.sort_by_key(fs::DirEntry::file_name);
        for session in ordered {
            if !session.file_type()?.is_dir() {
                continue;
            }
            let id = session.file_name().to_string_lossy().into_owned();
            if !legacy_id(&id) || existing.contains(&id) {
                continue;
            }
            match legacy_chat(&session.path(), id) {
                Ok(Some((project_id, chat))) => {
                    let index = project_id
                        .as_ref()
                        .and_then(|id| {
                            aliases.get(id).copied().or_else(|| {
                                next.projects.iter().position(|project| &project.id == id)
                            })
                        })
                        .unwrap_or_else(|| ungrouped_project(&mut next, &mut report));
                    existing.insert(chat.id.clone());
                    report.messages += chat.messages.len();
                    next.projects[index].chats.push(chat);
                    report.chats += 1;
                }
                Ok(None) | Err(_) => report.skipped += 1,
            }
        }

        for project in &mut next.projects {
            project.chats.sort_by(|a, b| {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        *workspace = next;
        Ok(report)
    }
}

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub(crate) fn data_dir() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    }
}

fn invalid_data(error: serde_json::Error) -> io::Error {
    if let Some(kind) = error.io_error_kind() {
        io::Error::new(kind, error)
    } else {
        io::Error::new(io::ErrorKind::InvalidData, error)
    }
}

fn read_optional_json<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::File::open(path) {
        Ok(file) => serde_json::from_reader(BufReader::new(file))
            .map(Some)
            .map_err(invalid_data),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn import_legacy_skills(
    directory: &Path,
    skills: &mut Vec<Skill>,
    report: &mut ImportReport,
) -> io::Result<()> {
    match fs::symlink_metadata(directory) {
        Ok(metadata) if !metadata.is_dir() => return Ok(()),
        Ok(_) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if skills
            .iter()
            .any(|skill| skill.name.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        let file = entry.path().join("SKILL.md");
        if fs::symlink_metadata(&file)
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= 128_000)
            && let Ok(content) = fs::read_to_string(&file)
            && !content.trim().is_empty()
        {
            skills.push(Skill { name, content });
            report.skills += 1;
        }
    }
    Ok(())
}

fn legacy_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
}

fn same_root(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

fn legacy_project(record: &Value) -> Option<Project> {
    let id = record["id"].as_str()?;
    let name = record["name"].as_str()?;
    let root = PathBuf::from(record["path"].as_str()?);
    if !legacy_id(id) || name.trim().is_empty() || !root.is_absolute() {
        return None;
    }
    Some(Project {
        id: id.into(),
        name: name.into(),
        root,
        color: record["color"]
            .as_str()
            .filter(|color| {
                matches!(
                    *color,
                    "blue" | "green" | "amber" | "purple" | "rose" | "teal"
                )
            })
            .map(str::to_owned),
        archived: record["ungrouped"].as_bool().unwrap_or(false),
        chats: Vec::new(),
    })
}

fn ungrouped_project(workspace: &mut Workspace, report: &mut ImportReport) -> usize {
    workspace
        .projects
        .iter()
        .position(|project| project.id == LEGACY_UNGROUPED)
        .unwrap_or_else(|| {
            workspace.projects.push(Project {
                id: LEGACY_UNGROUPED.into(),
                name: "Sin proyecto".into(),
                ..Project::default()
            });
            report.projects += 1;
            workspace.projects.len() - 1
        })
}

fn legacy_settings(config: Value) -> Settings {
    let ui = &config["ui"];
    let appearance = &ui["appearance"];
    let mut settings = Settings::default();
    if ui["theme"].as_str() == Some("light") {
        settings.theme = Theme::Light;
    }
    for (palette, name) in [(&mut settings.light, "light"), (&mut settings.dark, "dark")] {
        if let Ok(legacy) = serde_json::from_value::<Palette>(appearance[name].clone())
            && [&legacy.background, &legacy.sidebar, &legacy.accent]
                .into_iter()
                .all(|color| {
                    color.len() == 7
                        && color.starts_with('#')
                        && color[1..].bytes().all(|ch| ch.is_ascii_hexdigit())
                })
            && legacy.contrast <= 100
        {
            *palette = legacy;
        }
    }
    settings.font = appearance["font"]
        .as_str()
        .map_or(Font::System, |font| match font {
            "sans" => Font::Sans,
            "serif" => Font::Serif,
            "mono" => Font::Mono,
            _ => Font::System,
        });
    if let Some(size) = appearance["fontSize"]
        .as_u64()
        .filter(|size| (12..=18).contains(size))
    {
        settings.font_size = size as u8;
    }
    settings.translucent_sidebar = appearance["translucentSidebar"].as_bool().unwrap_or(true);
    settings.language = ui["language"].as_str().unwrap_or_default().into();
    settings.instructions = config["providerTools"]["instructions"]
        .as_str()
        .unwrap_or_default()
        .into();
    settings.follow_output = ui["followOutput"].as_bool().unwrap_or(true);
    settings.mention_core = ui["mentionCore"].as_bool().unwrap_or(true);
    settings.read_only = config["readOnly"].as_bool().unwrap_or(false);
    settings
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyEvent {
    seq: u64,
    kind: String,
    #[serde(default)]
    time: u64,
    origin: Option<u64>,
    message_id: Option<String>,
    provider_message_id: Option<String>,
    authored_at: Option<u64>,
    authored_text: Option<String>,
    title: Option<String>,
    message: Option<Value>,
    call: Option<Value>,
    state: Option<String>,
    #[serde(rename = "final")]
    final_message: Option<bool>,
    #[serde(default)]
    internal_warmup: bool,
}

impl LegacyEvent {
    fn order(&self) -> u64 {
        self.origin.unwrap_or(self.seq)
    }

    fn is_final(&self) -> bool {
        self.final_message == Some(true) || self.state.as_deref() == Some("final")
    }

    fn key(&self) -> String {
        let identity = match self.kind.as_str() {
            "assistant_message" => self
                .provider_message_id
                .as_deref()
                .or(self.message_id.as_deref()),
            "user_message" => self.message_id.as_deref(),
            "tool_call" => self.call.as_ref().and_then(|call| call["callId"].as_str()),
            _ => None,
        };
        if let Some(identity) = identity.filter(|value| !value.is_empty()) {
            format!("{}\0{identity}", self.kind)
        } else {
            format!("{}\0seq:{}", self.kind, self.seq)
        }
    }

    fn into_message(self, path: &Path) -> Option<Message> {
        if self.message.as_ref().is_some_and(is_continuation_message) {
            return None;
        }
        let (role, content) = match self.kind.as_str() {
            "user_message" => (
                Role::User,
                self.authored_text
                    .filter(|text| !text.trim().is_empty())
                    .or_else(|| {
                        self.message
                            .as_ref()
                            .and_then(|value| stored_text(path, value))
                    })?,
            ),
            "assistant_message"
                if self.is_final() || (self.state.is_none() && self.final_message.is_none()) =>
            {
                (Role::Assistant, stored_text(path, self.message.as_ref()?)?)
            }
            "tool_call" => {
                let call = self.call.as_ref()?;
                if call["nested"].as_bool() == Some(true) {
                    return None;
                }
                let name = call["summary"]["title"]
                    .as_str()
                    .or_else(|| call["tool"].as_str())?;
                let result = stored_text(path, &call["result"]).unwrap_or_default();
                (
                    Role::Tool,
                    if result.is_empty() {
                        name.into()
                    } else {
                        format!("{name}\n\n{result}")
                    },
                )
            }
            _ => return None,
        };
        (!content.trim().is_empty()).then_some(Message {
            role,
            content,
            timestamp: self.authored_at.unwrap_or(self.time),
            changes: None,
        })
    }
}

fn is_continuation_message(message: &Value) -> bool {
    let text = message["text"]
        .as_str()
        .or_else(|| message.as_str())
        .unwrap_or_default();
    let Some((tag, rest)) = text.trim_start().split_once("]]") else {
        return false;
    };
    let Some(token) = tag
        .strip_prefix("[[Programming with anything-HANDOFF:")
        .or_else(|| tag.strip_prefix("[[Programming with anything-RESUME:"))
        .or_else(|| tag.strip_prefix("[[CLF-HANDOFF:"))
        .or_else(|| tag.strip_prefix("[[CLF-RESUME:"))
    else {
        return false;
    };
    (16..=64).contains(&token.len())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        && rest.chars().next().is_none_or(char::is_whitespace)
}

fn stored_text(directory: &Path, value: &Value) -> Option<String> {
    if let Some(id) = value["assetId"].as_str().filter(|id| {
        id.strip_suffix(".txt").is_some_and(|name| {
            (8..=64).contains(&name.len()) && name.bytes().all(|ch| ch.is_ascii_hexdigit())
        })
    }) && value["truncated"].as_bool() == Some(true)
    {
        let assets = directory.join("assets");
        let file = assets.join(id);
        if fs::symlink_metadata(&assets).is_ok_and(|metadata| metadata.is_dir())
            && fs::symlink_metadata(&file)
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= 16 * 1024 * 1024)
            && let Ok(text) = fs::read_to_string(file)
        {
            return Some(text);
        }
    }
    value["text"]
        .as_str()
        .or_else(|| value.as_str())
        .map(str::to_owned)
}

fn merge_event(events: &mut BTreeMap<String, (u64, LegacyEvent)>, event: LegacyEvent) {
    if event.internal_warmup
        || !matches!(
            &*event.kind,
            "user_message" | "assistant_message" | "tool_call"
        )
    {
        return;
    }
    match events.entry(event.key()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert((event.order(), event));
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let (order, current) = entry.get_mut();
            *order = (*order).min(event.order());
            if (event.is_final(), event.seq) >= (current.is_final(), current.seq) {
                *current = event;
            }
        }
    }
}

fn legacy_chat(directory: &Path, id: String) -> io::Result<Option<(Option<String>, Chat)>> {
    let mut metadata = ["meta.json", "meta.backup.json"]
        .into_iter()
        .find_map(|name| {
            read_optional_json::<Value>(&directory.join(name))
                .ok()
                .flatten()
                .filter(|value| value["id"].as_str() == Some(&id))
        })
        .unwrap_or_default();
    let mut events = BTreeMap::new();
    match fs::File::open(directory.join("events.jsonl")) {
        Ok(file) => {
            for line in BufReader::new(file).split(b'\n') {
                let line = line?;
                if let Ok(event) = serde_json::from_slice::<LegacyEvent>(&line) {
                    if metadata.is_null() && event.kind == "session_start" {
                        metadata = serde_json::json!({
                            "title": event.title,
                            "startedAt": event.time,
                        });
                    }
                    merge_event(&mut events, event);
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    if let Ok(Some(snapshot)) =
        read_optional_json::<BTreeMap<String, LegacyEvent>>(&directory.join("messages.json"))
    {
        for (_, event) in snapshot {
            merge_event(&mut events, event);
        }
    }
    if let Ok(shards) = fs::read_dir(directory.join("messages")) {
        for shard in shards {
            let shard = shard?;
            if shard.file_type()?.is_file()
                && shard.path().extension().is_some_and(|ext| ext == "json")
                && let Ok(Some(event)) = read_optional_json::<LegacyEvent>(&shard.path())
            {
                merge_event(&mut events, event);
            }
        }
    }
    if metadata.is_null() && events.is_empty() {
        return Ok(None);
    }
    let mut ordered: Vec<_> = events.into_values().collect();
    ordered.sort_by_key(|(place, event)| (*place, event.seq));
    let messages: Vec<_> = ordered
        .into_iter()
        .filter_map(|(_, event)| event.into_message(directory))
        .collect();
    let project_id = metadata["projectId"].as_str().map(str::to_owned);
    let summary = metadata["lastHandoffId"]
        .as_str()
        .filter(|id| legacy_id(id))
        .and_then(|handoff| {
            read_optional_json::<Value>(&directory.join("handoffs").join(format!("{handoff}.json")))
                .ok()
                .flatten()
        })
        .and_then(|value| {
            value["text"]
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
        });
    let title = metadata["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
        .map_or_else(
            || {
                messages
                    .iter()
                    .find(|message| message.role == Role::User)
                    .map_or_else(
                        || "Chat anterior".into(),
                        |message| {
                            message
                                .content
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                .chars()
                                .take(80)
                                .collect()
                        },
                    )
            },
            str::to_owned,
        );
    let created_at = metadata["startedAt"]
        .as_u64()
        .or_else(|| messages.first().map(|message| message.timestamp))
        .unwrap_or(0);
    let updated_at = metadata["updatedAt"]
        .as_u64()
        .or_else(|| messages.last().map(|message| message.timestamp))
        .unwrap_or(created_at);
    Ok(Some((
        project_id,
        Chat {
            id,
            title,
            messages,
            created_at,
            updated_at,
            summary,
            ..Chat::default()
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_json(parent: &Path, name: &str, data: &Value) -> io::Result<()> {
        let path = parent.join(name);
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let file = fs::File::create(path)?;
        serde_json::to_writer(file, data).map_err(invalid_data)
    }

    #[test]
    fn store_replaces_workspace_and_retains_pending_exchange() -> io::Result<()> {
        let temporary = tempfile::tempdir()?;
        let store = Store::new(temporary.path().join("data").join("workspace.json"))?;
        let mut workspace = store.load()?;
        assert!(workspace.projects.is_empty());
        workspace.projects.push(Project {
            id: new_id(),
            name: "Prueba".into(),
            chats: vec![Chat {
                id: new_id(),
                phase: Phase::AwaitingResponse,
                pending_prompt: Some("## Instrucciones\nEscribe una función".into()),
                pending_plan: true,
                pinned: true,
                ..Chat::default()
            }],
            ..Project::default()
        });
        store.save(&workspace)?;
        assert_eq!(store.load()?, workspace);
        workspace.projects[0].chats[0].draft = "respuesta pegada".into();
        store.save(&workspace)?;
        assert_eq!(store.load()?, workspace);
        Ok(())
    }

    #[test]
    fn imports_legacy_catalog_canonical_messages_and_handoff_once() -> io::Result<()> {
        let temporary = tempfile::tempdir()?;
        let root = temporary.path();
        let project_id = new_id();
        let chat_id = new_id();
        let handoff_id = new_id();
        write_json(
            root,
            "state/projects.json",
            &json!([{
                "id": project_id, "name": "Proyecto", "path": root, "color": "teal"
            }]),
        )?;
        write_json(
            root,
            "config.json",
            &json!({
                "readOnly": true,
                "ui": {
                    "theme": "light", "language": "es", "followOutput": false,
                    "appearance": {
                        "font": "mono", "fontSize": 16, "translucentSidebar": false,
                        "light": {"background": "#ffffff", "sidebar": "#fafafa", "accent": "#1199aa", "contrast": 41}
                    }
                },
                "providerTools": {"instructions": "Usa acentos."}
            }),
        )?;
        let skill_directory = root.join("skills/comprobar-resultados");
        fs::create_dir_all(&skill_directory)?;
        fs::write(
            skill_directory.join("SKILL.md"),
            "Comprueba los resultados.",
        )?;
        let session = root.join("sessions").join(&chat_id);
        write_json(
            &session,
            "meta.backup.json",
            &json!({
                "id": chat_id, "title": "Conversación", "projectId": project_id,
                "startedAt": 123, "updatedAt": 234, "lastHandoffId": handoff_id
            }),
        )?;
        write_json(
            &session,
            &format!("handoffs/{handoff_id}.json"),
            &json!({
                "id": handoff_id, "sessionId": chat_id, "text": "Resumen anterior"
            }),
        )?;
        write_json(
            &session,
            "messages.json",
            &json!({
                "old": {"seq": 3, "origin": 3, "time": 130, "messageId": "old", "providerMessageId": "same",
                    "kind": "assistant_message", "final": true, "message": {"text": "Respuesta anterior"}}
            }),
        )?;
        write_json(
            &session,
            "messages/a.json",
            &json!({
                "seq": 8, "origin": 3, "time": 160, "messageId": "new", "providerMessageId": "same",
                "kind": "assistant_message", "state": "final",
                "message": {"text": "recorte", "assetId": "abcdef01.txt", "truncated": true}
            }),
        )?;
        fs::create_dir_all(session.join("assets"))?;
        fs::write(session.join("assets/abcdef01.txt"), "Respuesta completa 🦀")?;
        let file = fs::File::create(session.join("events.jsonl"))?;
        let mut writer = io::BufWriter::new(file);
        for event in [
            json!({"seq": 1, "time": 123, "kind": "user_message", "authoredText": "¿Funciona?",
                "message": {"text": "Petición y contexto de transporte"}}),
            json!({"seq": 2, "time": 129, "kind": "tool_call", "call": {"callId": "uno",
                "tool": "read_file", "result": {"text": "Resultado"}}}),
            json!({"seq": 4, "time": 140, "kind": "user_message",
                "message": {"text": "[[Programming with anything-RESUME:1234567890ABCDEF]]\nControl interno"}}),
            json!({"seq": 9, "time": 170, "kind": "assistant_message", "final": false,
                "message": {"text": "Respuesta parcial"}}),
        ] {
            serde_json::to_writer(&mut writer, &event).map_err(invalid_data)?;
            writer.write_all(b"\n")?;
        }
        writer.write_all(b"{invalid")?;
        writer.flush()?;
        let before = fs::read(session.join("events.jsonl"))?;

        let store = Store::new(root.join("manual/workspace.json"))?;
        let mut workspace = store.load()?;
        let report = store.import_legacy(&mut workspace, root)?;
        assert_eq!(
            report,
            ImportReport {
                projects: 1,
                chats: 1,
                messages: 3,
                skills: 1,
                skipped: 0
            }
        );
        assert_eq!(workspace.settings.theme, Theme::Light);
        assert_eq!(workspace.settings.light.accent, "#1199aa");
        assert_eq!(workspace.settings.font, Font::Mono);
        assert_eq!(workspace.settings.font_size, 16);
        assert_eq!(workspace.settings.language, "es");
        assert!(workspace.settings.read_only);
        assert!(!workspace.settings.follow_output);
        assert_eq!(workspace.skills[0].content, "Comprueba los resultados.");
        let project = &workspace.projects[0];
        assert_eq!(project.color.as_deref(), Some("teal"));
        let chat = &project.chats[0];
        assert_eq!(chat.title, "Conversación");
        assert_eq!(chat.summary.as_deref(), Some("Resumen anterior"));
        assert_eq!(
            chat.messages
                .iter()
                .map(|item| item.role)
                .collect::<Vec<_>>(),
            [Role::User, Role::Tool, Role::Assistant]
        );
        assert_eq!(chat.messages[0].content, "¿Funciona?");
        assert_eq!(chat.messages[1].content, "read_file\n\nResultado");
        assert_eq!(chat.messages[2].content, "Respuesta completa 🦀");
        assert_eq!(fs::read(session.join("events.jsonl"))?, before);
        assert_eq!(
            store.import_legacy(&mut workspace, root)?,
            ImportReport::default()
        );
        Ok(())
    }

    #[test]
    fn corrupt_workspace_is_reported_as_an_error() -> io::Result<()> {
        let temporary = tempfile::tempdir()?;
        let path = temporary.path().join("workspace.json");
        fs::write(&path, "{truncated")?;
        let store = Store::new(path)?;
        assert_eq!(store.load().unwrap_err().kind(), io::ErrorKind::InvalidData);
        Ok(())
    }

    #[test]
    fn only_one_writer_opens_workspace_until_lease_is_released() -> io::Result<()> {
        let temporary = tempfile::tempdir()?;
        let path = temporary.path().join("workspace.json");
        let store = Store::new(path.clone())?;
        let cloned = store.clone();
        drop(store);
        let second = Store::new(path.clone());
        assert!(matches!(second, Err(ref e) if e.kind() == io::ErrorKind::WouldBlock));
        drop(cloned);
        assert!(Store::new(path).is_ok());
        Ok(())
    }
}

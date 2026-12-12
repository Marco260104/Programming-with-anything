//! Finds the skills installed on this computer and in the project, from the same
//! folders the Electron app scanned (skill-library-sources.ts).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DiscoveredSkill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub source: &'static str,
    pub content: String,
}

struct Root {
    dir: PathBuf,
    source: &'static str,
    skip_top: Option<&'static str>,
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn roots(project: Option<&Path>) -> Vec<Root> {
    let mut roots = Vec::new();
    if let Some(project) = project {
        // Repository skills: every folder from the git root down to the project.
        let mut ancestors = vec![project.to_path_buf()];
        let mut dir = project.to_path_buf();
        let mut repository = dir.join(".git").exists();
        for _ in 0..24 {
            if repository {
                break;
            }
            let Some(parent) = dir.parent().map(Path::to_path_buf) else { break };
            ancestors.push(parent.clone());
            dir = parent;
            repository = dir.join(".git").exists();
        }
        let scoped: Vec<PathBuf> = if repository { ancestors.into_iter().rev().collect() } else { vec![project.to_path_buf()] };
        // Nearest folder first so a project skill wins over a parent's.
        for folder in scoped.iter().rev() {
            roots.push(Root { dir: folder.join(".agents").join("skills"), source: "repo", skip_top: None });
        }
        for sub in [".programming-with-anything", ".neural-jam", ".claude"] {
            roots.push(Root { dir: project.join(sub).join("skills"), source: "project", skip_top: None });
        }
    }
    if let Some(home) = home() {
        let own = env_dir("PROGRAMMING_WITH_ANYTHING_HOME").unwrap_or_else(|| home.join(".programming-with-anything"));
        let claude = env_dir("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
        roots.push(Root { dir: home.join(".agents").join("skills"), source: "user", skip_top: None });
        roots.push(Root { dir: own.join("skills"), source: "user", skip_top: Some(".system") });
        roots.push(Root { dir: home.join(".neural-jam").join("skills"), source: "user", skip_top: Some(".system") });
        roots.push(Root { dir: claude.join("skills"), source: "claude", skip_top: Some("synced") });
        if let Some(synced) = claude_synced(&claude) {
            roots.push(Root { dir: synced, source: "claude", skip_top: None });
        }
        roots.push(Root { dir: own.join("skills").join(".system"), source: "system", skip_top: None });
    }
    let admin = if cfg!(windows) {
        env_dir("ProgramData").unwrap_or_else(|| PathBuf::from("C:\\ProgramData")).join("Programming-with-anything")
    } else {
        PathBuf::from("/etc/programming-with-anything")
    };
    roots.push(Root { dir: admin.join("skills"), source: "admin", skip_top: None });
    roots
}

/// Skills Claude syncs from the signed-in account live in skills/synced/<org>_<user>.
fn claude_synced(claude: &Path) -> Option<PathBuf> {
    let file = if env_dir("CLAUDE_CONFIG_DIR").is_some() {
        claude.join(".claude.json")
    } else {
        claude.parent()?.join(".claude.json")
    };
    let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let account = value.get("oauthAccount")?;
    let org = account.get("organizationUuid")?.as_str()?;
    let user = account.get("accountUuid")?.as_str()?;
    let uuid = |s: &str| s.len() == 36 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    (uuid(org) && uuid(user)).then(|| claude.join("skills").join("synced").join(format!("{org}_{user}")))
}

/// Every skill that applies to this project, nearest scope first, one per name.
pub fn discover(project: Option<&Path>) -> Vec<DiscoveredSkill> {
    let mut found: Vec<DiscoveredSkill> = Vec::new();
    for root in roots(project) {
        collect(&root.dir, root.source, root.skip_top, 0, &mut found);
    }
    found
}

fn collect(dir: &Path, source: &'static str, skip_top: Option<&str>, depth: usize, found: &mut Vec<DiscoveredSkill>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !path.is_dir() || (depth == 0 && skip_top == Some(name.as_str())) || (name.starts_with('.') && name != ".system") {
            continue;
        }
        let file = path.join("SKILL.md");
        if file.is_file() {
            if let Some(skill) = load(&file, &name, source)
                && !found.iter().any(|s| s.name.eq_ignore_ascii_case(&skill.name))
            {
                found.push(skill);
            }
        } else if depth < 3 {
            collect(&path, source, None, depth + 1, found);
        }
    }
}

fn load(file: &Path, folder: &str, source: &'static str) -> Option<DiscoveredSkill> {
    let meta = std::fs::metadata(file).ok()?;
    if meta.len() > 2_000_000 {
        return None;
    }
    let content = std::fs::read_to_string(file).ok()?;
    let (name, description) = frontmatter(&content);
    let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| folder.to_owned());
    if name.chars().any(char::is_whitespace) {
        return None;
    }
    Some(DiscoveredSkill { name, description: description.unwrap_or_default(), path: file.to_path_buf(), source, content })
}

fn frontmatter(text: &str) -> (Option<String>, Option<String>) {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    let (mut name, mut description) = (None, None);
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_owned();
        match key.trim() {
            "name" => name = Some(value),
            "description" => description = Some(value),
            _ => {}
        }
    }
    (name, description)
}

/// The `/` word being typed at the end of a message, when every word before it is
/// also a `/skill` (the same leading chain `exchange::skills_for_request` reads).
/// Returns the byte offset where that word starts and the text after the `/`.
pub fn slash_query(text: &str) -> Option<(usize, &str)> {
    let start = text
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let query = text[start..].strip_prefix('/')?;
    text[..start]
        .split_whitespace()
        .all(|word| word.starts_with('/'))
        .then_some((start, query))
}

pub fn rea_query(text: &str) -> Option<(usize, &str)> {
    let start = text.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    let query = text[start..].strip_prefix('@')?;
    "rea".starts_with(&query.to_ascii_lowercase()).then_some((start, query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_frontmatter_and_nested_skills_nearest_first() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("app");
        let skill = project.join(".agents").join("skills").join("group").join("lint");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: lint\ndescription: \"Run the linter\"\n---\nBody").unwrap();
        let claude = project.join(".claude").join("skills").join("lint");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(claude.join("SKILL.md"), "---\nname: lint\n---\nOther").unwrap();
        let found: Vec<_> = discover(Some(&project)).into_iter().filter(|s| s.source != "user" && s.source != "claude").collect();
        let lint: Vec<_> = found.iter().filter(|s| s.name == "lint").collect();
        assert_eq!(lint.len(), 1);
        assert_eq!(lint[0].description, "Run the linter");
        assert_eq!(lint[0].source, "repo");
    }

    #[test]
    fn slash_query_follows_the_leading_skill_chain() {
        assert_eq!(slash_query("/"), Some((0, "")));
        assert_eq!(slash_query("/fro"), Some((0, "fro")));
        assert_eq!(slash_query("  /fro"), Some((2, "fro")));
        assert_eq!(slash_query("/frontend /des"), Some((10, "des")));
        assert_eq!(slash_query("/frontend "), None);
        assert_eq!(slash_query("hola /fro"), None);
        assert_eq!(slash_query("crea un sitio"), None);
        assert_eq!(slash_query("/añ"), Some((0, "añ")));
    }
    #[test]
    fn rea_mention_matches_only_the_current_word() {
        assert_eq!(rea_query("@"), Some((0, "")));
        assert_eq!(rea_query("analiza @re"), Some((8, "re")));
        assert_eq!(rea_query("name@example.com"), None);
        assert_eq!(rea_query("@react"), None);
        assert_eq!(rea_query("@rea "), None);
    }

}

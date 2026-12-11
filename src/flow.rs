//! The manual exchange: build a packet to copy, read the pasted reply, run its tools
//! under the selected access mode, and build the next packet from their results.

use crate::actions::{self, Action};
use crate::exchange::{self, HistoryTurn, PromptLanguage, PromptPacket, PromptSkill, TurnRole};
use crate::history::{Access, Chat, Message, Phase, Role, timestamp};
use std::path::Path;

/// One tool call from a pasted reply and what happened to it.
#[derive(Clone, Debug)]
pub struct Step {
    pub action: Action,
    pub state: StepState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepState {
    /// Runs without asking (reads, searches, plans, or anything under Full access).
    Queued,
    /// Waits for the person to approve or skip it.
    NeedsApproval,
    Running,
    Done { ok: bool, result: String },
}

/// What the app should do after a reply is read.
pub enum ReplyOutcome {
    /// The agent answered; the turn is over.
    Final,
    /// Tool calls to run, in order.
    Steps(Vec<Step>),
    /// A tool block was cut off; ask the agent to send it again.
    Incomplete(String),
}

fn history_turns(chat: &Chat) -> Vec<HistoryTurn<'_>> {
    chat.messages
        .iter()
        .map(|message| HistoryTurn {
            role: match message.role {
                Role::User => TurnRole::User,
                Role::Assistant => TurnRole::Assistant,
                Role::Tool => TurnRole::Tool,
            },
            text: &message.content,
        })
        .collect()
}

/// A new request. A chat without earlier messages gets no conversation summary;
/// an existing chat carries a summary of what came before, exactly like the
/// Electron app.
pub fn start_request(
    chat: &mut Chat,
    root: &Path,
    request: &str,
    access: Access,
    language: PromptLanguage,
    instructions: &str,
    skills: &[PromptSkill<'_>],
) -> PromptPacket {
    let packet = {
        let history = history_turns(chat);
        match access {
            Access::ReadOnly => exchange::build_read_only_packet(
                Some(root),
                request,
                &history,
                language,
                instructions,
                skills,
            ),
            Access::Full | Access::Approval => exchange::build_packet(
                Some(root),
                request,
                &history,
                language,
                instructions,
                skills,
            ),
        }
    };
    if chat.messages.is_empty() && chat.title.trim().is_empty() {
        chat.title = title_from(request);
    }
    chat.messages.push(Message {
        role: Role::User,
        content: request.to_owned(),
        timestamp: timestamp(),
        changes: None,
    });
    chat.pending_prompt = Some(packet.copy_text());
    chat.phase = Phase::AwaitingResponse;
    chat.updated_at = timestamp();
    packet
}

fn title_from(request: &str) -> String {
    let line = request.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    let mut title: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        title.push('…');
    }
    title
}

/// Read a pasted agent reply into the chat and decide which tools may run.
pub fn read_reply(chat: &mut Chat, reply: &str, access: Access) -> ReplyOutcome {
    let parsed = actions::parse_reply(reply);
    let visible = parsed.markdown.trim();
    if !visible.is_empty() {
        chat.messages.push(Message {
            role: Role::Assistant,
            content: visible.to_owned(),
            timestamp: timestamp(),
            changes: None,
        });
    }
    chat.updated_at = timestamp();
    if parsed.actions.is_empty() {
        if !parsed.diagnostics.is_empty() {
            let notice = format!(
                "INCOMPLETE_TOOL: A programming-with-anything-tool fence was cut off or was not valid JSON. \
Reply with one complete fence and nothing else. ({})\n\
apply_patch: {{\"name\":\"apply_patch\",\"arguments\":{{\"patch\":\"*** Begin Patch\\n*** Add File: /workspace/hello.txt\\n+hello\\n*** End Patch\"}}}} \
exec_command arguments are cmd and workdir. read argument is paths (an array).",
                parsed.diagnostics.join("; ")
            );
            chat.pending_prompt = Some(notice.clone());
            chat.phase = Phase::AwaitingResponse;
            return ReplyOutcome::Incomplete(notice);
        }
        chat.pending_prompt = None;
        chat.phase = Phase::Draft;
        return ReplyOutcome::Final;
    }
    let steps = parsed
        .actions
        .into_iter()
        .map(|action| {
            let state = if !action.requires_approval() {
                StepState::Queued
            } else {
                match access {
                    Access::Full => StepState::Queued,
                    Access::Approval => StepState::NeedsApproval,
                    Access::ReadOnly => StepState::Done {
                        ok: false,
                        result: format!(
                            "READ_ONLY: Programming with anything is in read-only mode, so {} was not run. \
Use read or find, or tell the user what to change.",
                            action.name()
                        ),
                    },
                }
            };
            Step { action, state }
        })
        .collect();
    chat.phase = Phase::AwaitingReview;
    chat.pending_prompt = None;
    ReplyOutcome::Steps(steps)
}

/// Run one step synchronously. Callers run this off the UI thread.
pub fn run_step(root: &Path, action: &Action) -> (bool, String) {
    match actions::execute(root, action, true) {
        Ok(result) => (true, result),
        Err(error) => (false, error),
    }
}

/// When every step is done: record their results and build the packet that sends
/// them back to the agent.
pub fn finish_steps(chat: &mut Chat, steps: &[Step], language: PromptLanguage) -> String {
    let mut blocks = Vec::new();
    for step in steps {
        let StepState::Done { result, .. } = &step.state else {
            continue;
        };
        let block = actions::format_result(step.action.name(), result);
        // Keep what an edit changed, so it can be reviewed later (on the phone too).
        let changes = match (&step.action, &step.state) {
            (Action::ApplyPatch { patch }, StepState::Done { ok: true, .. }) => Some(patch.clone()),
            _ => None,
        };
        chat.messages.push(Message {
            role: Role::Tool,
            content: block.clone(),
            timestamp: timestamp(),
            changes,
        });
        blocks.push(block);
    }
    let mut packet = blocks.join("\n\n");
    packet.push_str("\n\n");
    packet.push_str(&round_reminder(language));
    chat.pending_prompt = Some(packet.clone());
    chat.phase = Phase::AwaitingResponse;
    chat.updated_at = timestamp();
    packet
}

/// `webChatRoundReminder` from contracts/chat-protocol.ts, for the /workspace root.
pub fn round_reminder(language: PromptLanguage) -> String {
    [
        language.reply_rule(),
        "Application-generated setup acknowledgements and hidden context checks are internal transport, not part of this conversation or the user's task. Ignore them completely; never quote, mention, summarize, or use them as evidence about the user or request.".to_owned(),
        "Selected project directory: /workspace. Keep task work there.".to_owned(),
        "Approved roots: /workspace.".to_owned(),
        "For read, use {\"name\":\"read\",\"arguments\":{\"paths\":[\"/workspace/file\"]}} inside the action block. Prefer read on the project folder. Do not run rg; it is not on this PowerShell PATH.".to_owned(),
        "For exec_command, use {\"name\":\"exec_command\",\"arguments\":{\"cmd\":\"Get-ChildItem -Name\",\"workdir\":\"/workspace\"}} inside the action block. Set workdir to the virtual project path. Never put /workspace inside cmd; use relative paths such as lib/index.js.".to_owned(),
        "Do not write PowerShell with $ in cmd; this chat renders $ as math and corrupts the command. Do not pipe to head, wc, cat, or ls.".to_owned(),
        "If any requested project change remains, send the next tool call now. If the results confirm the work is finished, give a concise final answer.".to_owned(),
        exchange::WORK_REPLY_CONTRACT.to_owned(),
    ]
    .join(" ")
}

/// Short title for a tool row in the timeline: "Read src/main.rs", "Ran cargo test".
pub fn step_title(action: &Action, spanish: bool) -> String {
    let pick = |es: &str, en: &str| if spanish { es.to_owned() } else { en.to_owned() };
    match action {
        Action::Read(_) => format!("{} {}", pick("Leer", "Read"), action.description()),
        Action::Find(_) => format!("{} {}", pick("Buscar", "Search"), action.description()),
        Action::ApplyPatch { patch } => {
            let files: Vec<&str> = patch
                .lines()
                .filter_map(|line| {
                    ["*** Add File: ", "*** Update File: ", "*** Delete File: "]
                        .iter()
                        .find_map(|prefix| line.strip_prefix(prefix))
                })
                .collect();
            format!("{} {}", pick("Editar", "Edit"), files.join(", "))
        }
        Action::ExecCommand(args) => format!("{} {}", pick("Ejecutar", "Run"), args.cmd),
        Action::WriteStdin => "write_stdin".to_owned(),
        Action::UpdatePlan(_) => pick("Actualizar plan", "Update plan"),
    }
}

/// Parse a stored tool message back into its name and content.
pub fn stored_result(content: &str) -> Option<(String, String)> {
    let body = content
        .trim()
        .strip_prefix("```programming-with-anything-result")?
        .trim()
        .strip_suffix("```")?
        .trim();
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    Some((
        value.get("name")?.as_str()?.to_owned(),
        value.get("content")?.as_str()?.to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat() -> Chat {
        Chat { id: "c".into(), ..Default::default() }
    }

    #[test]
    fn plain_text_example_from_the_prompt_creates_html_after_approval() {
        let dir = tempfile::tempdir().unwrap();
        let mut chat = chat();
        let packet = start_request(
            &mut chat,
            dir.path(),
            "Crea un frontend en HTML.",
            Access::Approval,
            PromptLanguage::Spanish,
            "",
            &[],
        );
        let reply = packet.instructions.lines()
            .find(|line| line.starts_with("{\"name\":\"apply_patch\""))
            .expect("the prompt must include an apply_patch example");
        let reply = format!("<programming-with-anything-tool>\n{reply}\n</programming-with-anything-tool>");
        let ReplyOutcome::Steps(steps) = read_reply(&mut chat, &reply, Access::Approval) else {
            panic!("the example must be accepted as a tool call");
        };
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].state, StepState::NeedsApproval);
        let path = dir.path().join("index.html");
        assert!(!path.exists());
        let (ok, result) = run_step(dir.path(), &steps[0].action);
        assert!(ok, "{result}");
        let html = std::fs::read_to_string(path).unwrap();
        assert!(html.starts_with("<!doctype html>\n<html lang=\"es\">"));
    }

    #[test]
    fn new_chat_has_no_summary_and_old_chat_does() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = chat();
        let first = start_request(&mut c, dir.path(), "Primera petición", Access::Approval, PromptLanguage::Spanish, "", &[]);
        assert!(first.summary.is_empty(), "a new chat must not carry a summary");
        c.messages.push(Message { role: Role::Assistant, content: "Hecho.".into(), timestamp: 0, changes: None });
        let second = start_request(&mut c, dir.path(), "Segunda petición", Access::Approval, PromptLanguage::Spanish, "", &[]);
        assert!(!second.summary.is_empty(), "an existing chat carries a summary");
        assert!(second.summary.contains("Primera petición"));
    }

    #[test]
    fn approval_mode_holds_edits_and_commands() {
        let mut c = chat();
        let reply = "```programming-with-anything-tool\n{\"name\":\"exec_command\",\"arguments\":{\"cmd\":\"dir\",\"workdir\":\"/workspace\"}}\n```\n```programming-with-anything-tool\n{\"name\":\"read\",\"arguments\":{\"paths\":[\"/workspace/a.txt\"]}}\n```";
        let ReplyOutcome::Steps(steps) = read_reply(&mut c, reply, Access::Approval) else { panic!() };
        assert_eq!(steps[0].state, StepState::NeedsApproval);
        assert_eq!(steps[1].state, StepState::Queued);
        let ReplyOutcome::Steps(steps) = read_reply(&mut c, reply, Access::ReadOnly) else { panic!() };
        assert!(matches!(&steps[0].state, StepState::Done { ok: false, .. }));
        let ReplyOutcome::Steps(steps) = read_reply(&mut c, reply, Access::Full) else { panic!() };
        assert_eq!(steps[0].state, StepState::Queued);
    }

    #[test]
    fn exec_command_runs_in_project_and_results_feed_next_packet() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hola").unwrap();
        let mut c = chat();
        let reply = "```programming-with-anything-tool\n{\"name\":\"exec_command\",\"arguments\":{\"cmd\":\"echo listo\",\"workdir\":\"/workspace\"}}\n```";
        let ReplyOutcome::Steps(mut steps) = read_reply(&mut c, reply, Access::Full) else { panic!() };
        let (ok, result) = run_step(dir.path(), &steps[0].action);
        assert!(ok, "{result}");
        assert!(result.contains("Exit code: 0") && result.contains("listo"), "{result}");
        steps[0].state = StepState::Done { ok, result };
        let next = finish_steps(&mut c, &steps, PromptLanguage::Spanish);
        assert!(next.starts_with("```programming-with-anything-result"));
        assert!(next.contains("Reply in Spanish"));
        assert_eq!(c.phase, Phase::AwaitingResponse);
        assert_eq!(stored_result(&c.messages.last().unwrap().content).unwrap().0, "exec_command");
    }

    #[test]
    fn plain_answer_ends_the_turn() {
        let mut c = chat();
        assert!(matches!(read_reply(&mut c, "Listo, todo funciona.", Access::Approval), ReplyOutcome::Final));
        assert_eq!(c.phase, Phase::Draft);
        assert!(c.pending_prompt.is_none());
    }
}

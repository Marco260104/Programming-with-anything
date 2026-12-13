//! "Mobile access": the top-bar button, its dialog, and the answers to what the
//! phone asks for. Phone requests run here, on the window's own update loop, so
//! they change the workspace exactly as the desktop controls do.

use super::{App, truncate};
use crate::flow::{self, StepState};
use crate::history::{Access, Phase, Role};
use crate::mobile::{Answer, Command, Event, Stage, Status};
use crate::theme::{self, px};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, RichText, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use serde_json::{Value, json};
use std::hash::{Hash, Hasher};

const HISTORY_PAGE: usize = 24;
const REPORT_PAGE: usize = 6000;

fn rea_result(name: &str) -> bool {
    matches!(name, "inspect_binary" | "inspect_javascript" | "search_binary_strings")
}

fn report_version(block: &str) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    block.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn report_page(text: &str, page: usize) -> Result<&str, String> {
    let start = page.checked_mul(REPORT_PAGE).filter(|start| *start < text.len()).ok_or("Invalid report page")?;
    let end = start.saturating_add(REPORT_PAGE).min(text.len());
    Ok(&text[text.floor_char_boundary(start)..text.floor_char_boundary(end)])
}

fn read_report(block: &str, version: &str, page: usize) -> Result<Value, String> {
    if report_version(block) != version { return Err("Report changed. Refresh the chat.".into()); }
    let (name, content) = flow::stored_result(block).ok_or("Invalid report")?;
    if !rea_result(&name) { return Err("Expected an REA result".into()); }
    Ok(json!({"content":report_page(&content, page)?, "page":page, "pages":content.len().div_ceil(REPORT_PAGE)}))
}

#[test]
fn report_pages_preserve_unicode_and_reject_stale_requests() {
    let content = format!("{}🗒️{}", "a".repeat(REPORT_PAGE-1), "á".repeat(REPORT_PAGE));
    let block = crate::actions::format_result("inspect_binary", &content);
    let version = report_version(&block);
    let mut all = String::new();
    for index in 0..4 {
        let result = read_report(&block, &version, index).unwrap();
        all.push_str(result["content"].as_str().unwrap());
    }
    assert_eq!(all, content);
    assert!(read_report(&block, &version, 4).is_err());
    assert!(read_report(&block, &version, usize::MAX).is_err());
    assert!(read_report(&block, "changed", 0).is_err());
    let other = crate::actions::format_result("read", &content);
    assert!(read_report(&other, &report_version(&other), 0).is_err());
}

fn history_window(len: usize, before: Option<usize>) -> std::ops::Range<usize> {
    let end = before.unwrap_or(len).min(len);
    end.saturating_sub(HISTORY_PAGE)..end
}

#[test]
fn history_pages_cover_every_message_once() {
    for len in [0, 1, 24, 25, 48, 71, 201] {
        let mut page = history_window(len, None);
        let mut seen = Vec::new();
        loop {
            assert!(page.len() <= HISTORY_PAGE);
            seen.extend(page.clone().rev());
            if page.start == 0 { break; }
            let older = history_window(len, Some(page.start));
            assert_eq!(history_window(len, Some(older.end + HISTORY_PAGE)), page);
            page = older;
        }
        assert_eq!(seen, (0..len).rev().collect::<Vec<_>>());
    }
    assert_eq!(history_window(51, Some(usize::MAX)), 27..51);
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Draft => "draft",
        Phase::AwaitingResponse => "awaiting_response",
        Phase::AwaitingReview => "awaiting_review",
    }
}

fn access_name(access: Access) -> &'static str {
    match access {
        Access::Full => "full",
        Access::Approval => "approval",
        Access::ReadOnly => "read_only",
    }
}

impl App {
    /// Answer every phone request that arrived since the last frame.
    pub(super) fn serve_mobile(&mut self, ctx: &egui::Context) {
        self.mobile.set_spanish(self.spanish());
        for call in self.mobile.take_calls() {
            let answer = self.mobile_command(call.command);
            let _ = call.reply.send(answer);
        }
        // Tell the person on the computer who signs in, and about wrong keys.
        for event in self.mobile.take_events() {
            let text = match &event {
                Event::SignedIn(device) => if self.spanish() {
                    format!("Nuevo dispositivo conectado: {device}.")
                } else {
                    format!("New device signed in: {device}.")
                },
                Event::Failed(left) => if self.spanish() {
                    format!("Intento de acceso móvil con una clave incorrecta. Le quedan {left} intentos.")
                } else {
                    format!("Mobile sign-in attempt with a wrong key. {left} tries left.")
                },
                Event::Locked => self.t("Acceso móvil bloqueado por intentos fallidos. Genera una clave nueva.", "Mobile sign-in locked after failed attempts. Generate a new key.").to_owned(),
            };
            self.notify(text);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        // Turn access off when no phone has used it for the chosen time.
        let minutes = self.ws.settings.mobile_idle_minutes;
        if minutes > 0 && self.mobile.idle_for().is_some_and(|idle| idle.as_secs() >= u64::from(minutes) * 60) {
            self.mobile.stop();
            self.notify(self.t("Acceso móvil apagado por inactividad.", "Mobile access turned off after being idle."));
        }
        if self.mobile.active() {
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
    }

    fn known_chat(&self, project: &str, chat: &str) -> Result<(), String> {
        let found = self
            .ws
            .projects
            .iter()
            .find(|p| p.id == project)
            .is_some_and(|p| p.chats.iter().any(|c| c.id == chat));
        if found { Ok(()) } else { Err("Chat not found".into()) }
    }

    /// Show the chat the phone is working on, so both screens stay in step.
    fn focus_chat(&mut self, project: &str, chat: &str) -> Result<(), String> {
        self.known_chat(project, chat)?;
        if self.ws.selected_project.as_deref() != Some(project) || self.ws.selected_chat.as_deref() != Some(chat) {
            self.select_chat(project, chat);
        }
        Ok(())
    }

    fn review_matches(&self, project: &str, chat: &str) -> bool {
        self.review.as_ref().is_some_and(|r| r.project == project && r.chat == chat)
    }

    fn mobile_command(&mut self, command: Command) -> Result<Answer, String> {
        match command {
            Command::State => {
                let projects: Vec<Value> = self
                    .ws
                    .projects
                    .iter()
                    .map(|p| {
                        let mut chats: Vec<_> = p.chats.iter().collect();
                        chats.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
                        json!({
                            "id": p.id,
                            "name": p.name,
                            "chats": chats.iter().map(|c| json!({
                                "id": c.id,
                                "title": c.title,
                                "updated": c.updated_at,
                                "phase": phase_name(c.phase),
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                Ok(json!({
                    "projects": projects,
                    "selected_project": self.ws.selected_project,
                    "selected_chat": self.ws.selected_chat,
                    "access": access_name(self.ws.settings.access),
                    "lang": if self.spanish() { "es" } else { "en" },
                }))
            }
            Command::Skills => {
                self.refresh_skills(false);
                let skills: Vec<Value> = self
                    .all_skills()
                    .into_iter()
                    .map(|(name, description, _)| json!({ "name": name, "description": truncate(&description, 160) }))
                    .collect();
                Ok(json!({ "skills": skills }))
            }
            Command::ReaFiles { project, path, query, filter } => {
                let root = self.project_root(&project).ok_or("Project not found")?;
                return Ok(Answer::ReaFiles { root, path, query, filter });
            }
            Command::ReaPage { project, chat, index, version, page } => {
                let message = self.ws.projects.iter().find(|p| p.id == project)
                    .and_then(|p| p.chats.iter().find(|c| c.id == chat))
                    .and_then(|c| c.messages.get(index))
                    .filter(|m| matches!(m.role, Role::Tool)).ok_or("Report not found")?;
                read_report(&message.content, &version, page)
            }
            Command::Chat { project, chat, since, before } => self.mobile_chat(&project, &chat, since, before),
            Command::Send { project, chat, text } => {
                if !self.ws.projects.iter().any(|p| p.id == project) {
                    return Err("Project not found".into());
                }
                match chat {
                    Some(chat) => self.focus_chat(&project, &chat)?,
                    None => {
                        self.ws.selected_project = Some(project.clone());
                        self.ws.selected_chat = None;
                    }
                }
                let packet = self.begin_turn(&project, text.trim(), false).ok_or("Could not start the request")?;
                self.notify(self.t("Petición recibida desde el móvil.", "Request received from the phone."));
                Ok(json!({ "chat": self.ws.selected_chat, "prompt": packet }))
            }
            Command::Reply { project, chat, text } => {
                self.focus_chat(&project, &chat)?;
                // A second tap or a retried request must not record the reply twice.
                if self.selected_chat().is_none_or(|c| c.phase != Phase::AwaitingResponse) {
                    return Err(if self.spanish() { "Este chat ya no espera una respuesta." } else { "This chat is not waiting for a reply." }.into());
                }
                self.apply_reply(text.trim());
                Ok(json!({ "ok": true }))
            }
            Command::Decide { project, chat, index, approve } => {
                if !self.review_matches(&project, &chat) {
                    return Err("Nothing is waiting for approval".into());
                }
                self.decide(index, approve);
                Ok(json!({ "ok": true }))
            }
            Command::ApproveAll { project, chat } => {
                if !self.review_matches(&project, &chat) {
                    return Err("Nothing is waiting for approval".into());
                }
                self.approve_all();
                Ok(json!({ "ok": true }))
            }
            Command::Cancel { project, chat } => {
                self.focus_chat(&project, &chat)?;
                self.cancel_turn();
                Ok(json!({ "ok": true }))
            }
            Command::RenameChat { project, chat, title } => {
                self.known_chat(&project, &chat)?;
                if let Some(chat) = self.chat_mut(&project, &chat) {
                    chat.title = title;
                    self.dirty = true;
                }
                Ok(json!({ "ok": true }))
            }
            Command::DeleteChat { project, chat } => {
                self.known_chat(&project, &chat)?;
                self.delete_chat(&project, &chat);
                Ok(json!({ "ok": true }))
            }
            Command::NewChat { project } => {
                if !self.ws.projects.iter().any(|p| p.id == project) {
                    return Err("Project not found".into());
                }
                self.new_chat(&project);
                Ok(json!({ "chat": self.ws.selected_chat }))
            }
            Command::Access(name) => {
                self.ws.settings.access = match name.as_str() {
                    "full" => Access::Full,
                    "approval" => Access::Approval,
                    "read_only" => Access::ReadOnly,
                    _ => return Err("Unknown access mode".into()),
                };
                self.dirty = true;
                Ok(json!({ "ok": true }))
            }
        }.map(Answer::Ready)
    }

    fn mobile_chat(&self, project: &str, chat_id: &str, since: u64, before: Option<usize>) -> Result<Value, String> {
        let chat = self
            .ws
            .projects
            .iter()
            .find(|p| p.id == project)
            .and_then(|p| p.chats.iter().find(|c| c.id == chat_id))
            .ok_or("Chat not found")?;
        let review = self.review.as_ref().filter(|r| r.project == project && r.chat == chat_id);
        let window = history_window(chat.messages.len(), before);
        // A cheap fingerprint so an unchanged chat costs the phone a few bytes.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        window.hash(&mut hasher);
        (chat.updated_at, chat.messages.len(), phase_name(chat.phase), chat.title.as_str()).hash(&mut hasher);
        chat.pending_prompt.as_ref().map(String::len).hash(&mut hasher);
        if let Some(review) = review {
            for step in &review.steps {
                step.state.hash(&mut hasher);
            }
        }
        let version = hasher.finish() >> 11; // stays exact as a JavaScript number
        if since == version {
            return Ok(json!({ "unchanged": true, "v": version }));
        }
        let es = self.spanish();
        let messages: Vec<Value> = chat.messages[window.clone()]
            .iter()
            .enumerate()
            .filter_map(|(index, m)| match m.role {
                Role::User => Some(json!({ "role": "user", "content": truncate(&m.content, 40_000) })),
                Role::Assistant => Some(json!({ "role": "assistant", "content": truncate(&m.content, 60_000) })),
                Role::Tool => flow::stored_result(&m.content).map(|(name, content)| {
                    let paged = rea_result(&name) && content.len() > REPORT_PAGE;
                    let page = paged.then(|| json!({"index":window.start + index,"version":report_version(&m.content),
                        "pages":content.len().div_ceil(REPORT_PAGE)}));
                    let failed = content.starts_with("SKIPPED") || content.starts_with("READ_ONLY") || content.contains("Exit code: 1");
                    json!({
                        "role": "tool",
                        "name": name,
                        "method_view": crate::rea::method_view::preview(&name, &content),
                        "methods": crate::actions::method_choices(&name, &content),
                        "report_page": page,
                        "content": if paged { report_page(&content, 0).unwrap_or_default().to_owned() } else { truncate(&content, 6_000) },
                        "failed": failed,
                        "changes": m.changes.as_deref().map(|c| truncate(c, 60_000)),
                    })
                }),
            })
            .collect();
        let review = review.map(|r| {
            let steps: Vec<Value> = r
                .steps
                .iter()
                .enumerate()
                .map(|(index, s)| {
                    let (state, ok, result) = match &s.state {
                        StepState::Queued => ("queued", false, String::new()),
                        StepState::NeedsApproval => ("approval", false, String::new()),
                        StepState::Running => ("running", false, String::new()),
                        StepState::Done { ok, result } => ("done", *ok, truncate(result.lines().next().unwrap_or_default(), 200)),
                    };
                    json!({
                        "index": index,
                        "title": truncate(&flow::step_title(&s.action, es), 200),
                        "detail": if state == "approval" { truncate(&s.action.description(), 20_000) } else { String::new() },
                        "patch": matches!(s.action, crate::actions::Action::ApplyPatch { .. }),
                        "state": state,
                        "ok": ok,
                        "result": result,
                    })
                })
                .collect();
            json!({ "steps": steps })
        });
        Ok(json!({
            "v": version,
            "title": chat.title,
            "phase": phase_name(chat.phase),
            "history_size": HISTORY_PAGE,
            "history_start": window.start,
            "history_end": window.end,
            "history_total": chat.messages.len(),
            "messages": messages,
            "pending_prompt": if chat.phase == Phase::AwaitingResponse { chat.pending_prompt.as_deref() } else { None },
            // After the actions run, the packet carries their results back to the agent.
            "pending_kind": if chat.messages.last().is_some_and(|m| m.role == Role::Tool) { "results" } else { "request" },
            "review": review,
        }))
    }

    // ---------- top bar button ----------

    pub(super) fn mobile_button(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let active = self.mobile.active();
        let busy = self.mobile.busy();
        let label = if active { self.t("Móvil activo", "Mobile on") } else { self.t("Acceso móvil", "Mobile access") };
        let font = theme::semibold(px(11.0));
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.ink);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(galley.size().x + 44.0, 30.0), Sense::click());
        let painter = ui.painter();
        let fill = if response.hovered() || self.mobile.dialog { p.hover } else { p.sunk };
        painter.rect_filled(rect, CornerRadius::same(theme::R_SM), fill);
        // A slightly heavier green frame while the link is live, so it reads at a glance.
        let (edge, width) = if active { (p.green, 2.0_f32) } else { (p.line, 1.0_f32) };
        painter.rect_stroke(rect, CornerRadius::same(theme::R_SM), Stroke::new(width, edge), StrokeKind::Inside);
        let icon_at = egui::pos2(rect.left() + 16.0, rect.center().y);
        painter.text(icon_at, Align2::CENTER_CENTER, ph::DEVICE_MOBILE, theme::icon(15.0), p.ink);
        if active || busy {
            // A small live dot that breathes while the tunnel is open.
            let t = ui.input(|i| i.time) as f32;
            let glow = if busy { 0.5 + 0.5 * (t * 6.0).sin() } else { 0.65 + 0.35 * (t * 2.2).sin() };
            let color = if busy { p.faint } else { p.green };
            let dot = egui::pos2(rect.left() + 22.0, rect.top() + 8.5);
            painter.circle_filled(dot, 5.5, color.gamma_multiply(0.25 * glow));
            painter.circle_filled(dot, 3.0, color);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        painter.galley(egui::pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0), galley, p.ink);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let tip = if active {
            self.t("Acceso móvil activo", "Mobile access is on")
        } else {
            self.t("Controla tus proyectos desde el celular", "Control your projects from your phone")
        };
        if response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.mobile.dialog = !self.mobile.dialog;
        }
    }

    // ---------- dialog ----------

    pub(super) fn mobile_dialog(&mut self, ctx: &egui::Context) {
        if !self.mobile.dialog {
            return;
        }
        let p = self.palette;
        let modal = egui::Modal::new(egui::Id::new("mobile-access"))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(
                egui::Frame::new()
                    .fill(p.popover)
                    .stroke(Stroke::new(1.0_f32, p.edge))
                    .corner_radius(CornerRadius::same(theme::R_LG + 4))
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                // Fade and lift in when the dialog opens.
                let shown = ctx.animate_bool_with_time(egui::Id::new("mobile-access-anim"), true, 0.22);
                ui.set_opacity(shown);
                ui.add_space((1.0 - shown) * 10.0);
                self.mobile_dialog_body(ui);
            });
        if modal.should_close() {
            self.mobile.dialog = false;
        }
    }

    fn mobile_dialog_body(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let es = self.spanish();
        ui.horizontal(|ui| {
            let logo = if p.dark { egui::include_image!("../../assets/mark-dark.png") } else { egui::include_image!("../../assets/mark-light.png") };
            ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(30.0, 30.0 * 256.0 / 250.0)));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(self.t("Acceso móvil", "Mobile access")).font(theme::semibold(px(16.0))).color(p.ink));
                ui.label(RichText::new(self.t("Controla tus proyectos desde el celular", "Control your projects from your phone")).font(theme::ui(px(11.0))).color(p.faint));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if widgets::icon_button(ui, &p, ph::X, 28.0, self.t("Cerrar", "Close")).clicked() {
                    self.mobile.dialog = false;
                }
            });
        });
        ui.add_space(14.0);
        match self.mobile.status() {
            Status::Off => self.mobile_intro(ui, None),
            Status::Failed(error) => self.mobile_intro(ui, Some(error)),
            Status::Starting(stage) => self.mobile_progress(ui, stage, es),
            Status::Ready { url } => self.mobile_ready(ui, &url),
        }
    }

    fn mobile_intro(&mut self, ui: &mut Ui, error: Option<String>) {
        let p = self.palette;
        let points = [
            (ph::LINK, self.t("Genera un link privado.", "Generate a private link.")),
            (ph::QR_CODE, self.t("Ábrelo en el celular o escanea el código.", "Open it on your phone or scan the code.")),
            (ph::KEY, self.t("Entra con la clave que aparece aquí.", "Sign in with the key shown here.")),
        ];
        for (icon, text) in points {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).font(theme::icon(16.0)).color(p.soft));
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(text).font(theme::ui(px(11.5))).color(p.soft)).wrap());
            });
            ui.add_space(6.0);
        }
        self.encryption_note(ui);
        ui.add_space(6.0);
        self.idle_setting(ui);
        if let Some(error) = error {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(p.red_wash)
                .stroke(Stroke::new(1.0_f32, p.red_line))
                .corner_radius(CornerRadius::same(theme::R_MD))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(error).font(theme::ui(px(11.0))).color(p.red)).wrap());
                });
        }
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            if widgets::text_button(ui, &p, self.t("Generar link móvil", "Generate mobile link"), true, Some(ph::LINK)).clicked() {
                self.mobile.start(ui.ctx());
            }
        });
        ui.add_space(4.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(self.t("La app debe seguir abierta mientras usas el celular.", "Keep the app open while you use the phone.")).font(theme::ui(px(10.0))).color(p.faint));
        });
    }

    fn mobile_progress(&mut self, ui: &mut Ui, stage: Stage, es: bool) {
        let p = self.palette;
        let stages = [
            (Stage::Checking, if es { "Preparando" } else { "Preparing" }),
            (Stage::Downloading, if es { "Descargando componentes (solo la primera vez)" } else { "Downloading components (first time only)" }),
            (Stage::Verifying, if es { "Comprobando la descarga" } else { "Checking the download" }),
            (Stage::Starting, if es { "Iniciando" } else { "Starting" }),
            (Stage::Connecting, if es { "Creando el link" } else { "Creating the link" }),
            (Stage::Publishing, if es { "Publicando el link" } else { "Publishing the link" }),
        ];
        let current = stages.iter().position(|(s, _)| *s == stage).unwrap_or(0);
        let time = ui.input(|i| i.time) as f32;
        for (index, (_, label)) in stages.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
            let painter = ui.painter();
            let center = egui::pos2(rect.left() + 12.0, rect.center().y);
            let (ink, weight) = if index < current {
                painter.circle_filled(center, 8.0, p.green_wash);
                painter.text(center, Align2::CENTER_CENTER, ph::CHECK, theme::icon(11.0), p.green);
                (p.soft, theme::ui(px(11.5)))
            } else if index == current {
                // A rotating arc as the spinner.
                let start = time * 5.0;
                let points: Vec<egui::Pos2> = (0..=20)
                    .map(|i| {
                        let a = start + i as f32 / 20.0 * std::f32::consts::PI * 1.4;
                        center + egui::vec2(a.cos(), a.sin()) * 7.0
                    })
                    .collect();
                painter.add(egui::Shape::line(points, Stroke::new(2.0_f32, p.ink)));
                (p.ink, theme::semibold(px(11.5)))
            } else {
                painter.circle_stroke(center, 7.0, Stroke::new(1.0_f32, p.line));
                (p.faint, theme::ui(px(11.5)))
            };
            painter.text(egui::pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, *label, weight, ink);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            if widgets::text_button(ui, &p, self.t("Cancelar", "Cancel"), false, None).clicked() {
                self.mobile.stop();
            }
        });
    }

    fn mobile_ready(&mut self, ui: &mut Ui, url: &str) {
        let p = self.palette;
        let key = self.mobile.key().unwrap_or_default().to_owned();
        ui.horizontal(|ui| {
            // QR code of the link, drawn as crisp squares on white for any camera.
            let side = 148.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(theme::R_MD), Color32::WHITE);
            if let Some(code) = self.mobile.qr(url) {
                let size = code.size();
                let quiet = 3;
                let cell = (side - 8.0) / (size + quiet * 2) as f32;
                let origin = rect.min + egui::vec2(4.0, 4.0) + egui::vec2(cell, cell) * quiet as f32;
                for y in 0..size {
                    for x in 0..size {
                        if code.get_module(x, y) {
                            let min = origin + egui::vec2(x as f32 * cell, y as f32 * cell);
                            ui.painter().rect_filled(egui::Rect::from_min_size(min, egui::vec2(cell + 0.3, cell + 0.3)), CornerRadius::ZERO, Color32::BLACK);
                        }
                    }
                }
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(egui_phosphor::fill::CIRCLE).font(theme::icon_fill(9.0)).color(p.green));
                    ui.label(RichText::new(self.t("Activo", "On")).font(theme::semibold(px(11.5))).color(p.green));
                });
                ui.add_space(2.0);
                ui.label(RichText::new(self.t("Escanea el código o abre el link en el celular.", "Scan the code or open the link on your phone.")).font(theme::ui(px(11.0))).color(p.soft));
                ui.add_space(6.0);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::LOCK_KEY).font(theme::icon(13.0)).color(p.green));
                    ui.label(RichText::new(self.t("Cifrado de extremo a extremo", "End-to-end encrypted")).font(theme::ui(px(10.5))).color(p.soft));
                });
                if self.mobile.locked() {
                    ui.label(RichText::new(self.t("Inicio de sesión bloqueado por intentos fallidos. Genera una clave nueva.", "Sign-in locked after failed attempts. Generate a new key.")).font(theme::ui(px(10.5))).color(p.red));
                }
            });
        });
        ui.add_space(14.0);
        let mut copy = None;
        let mut field = |ui: &mut Ui, title: &str, value: &str, mono_size: f32| {
            ui.label(RichText::new(title).font(theme::semibold(px(10.5))).color(p.faint));
            ui.add_space(2.0);
            egui::Frame::new()
                .fill(p.sunk)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(theme::R_MD))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let width = ui.available_width() - 34.0;
                        ui.add_sized([width.max(40.0), 22.0], egui::Label::new(RichText::new(value).font(theme::mono(px(mono_size))).color(p.ink)).truncate());
                        if widgets::icon_button(ui, &p, ph::COPY, 26.0, "Copy").clicked() {
                            copy = Some(value.to_owned());
                        }
                    });
                });
            ui.add_space(8.0);
        };
        field(ui, self.t("LINK", "LINK"), url, 11.0);
        field(ui, self.t("CLAVE DE ACCESO", "ACCESS KEY"), &key, 14.0);
        if let Some(text) = copy {
            ui.ctx().copy_text(text);
            self.notify(self.t("Copiado.", "Copied."));
        }
        ui.label(RichText::new(self.t(
            "El link y la clave dejan de funcionar al detener el acceso o cerrar la app.",
            "The link and key stop working when you stop access or close the app.",
        )).font(theme::ui(px(10.5))).color(p.faint));
        ui.add_space(14.0);
        self.device_list(ui);
        ui.add_space(10.0);
        self.idle_setting(ui);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if widgets::text_button(ui, &p, self.t("Abrir link", "Open link"), false, Some(ph::ARROW_SQUARE_OUT)).clicked() {
                super::open_url(url);
            }
            if widgets::text_button(ui, &p, self.t("Nueva clave", "New key"), false, Some(ph::ARROWS_CLOCKWISE)).on_hover_text(self.t("Cierra todas las sesiones del celular", "Signs every phone out")).clicked() {
                self.mobile.regenerate_key();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::text_button(ui, &p, self.t("Detener acceso", "Stop access"), true, Some(ph::STOP)).clicked() {
                    self.mobile.stop();
                    self.notify(self.t("Acceso móvil detenido.", "Mobile access stopped."));
                }
            });
        });
        // Keep the device count fresh while the dialog is open.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    }

    /// The fourth point under the three steps, in the same plain style.
    fn encryption_note(&self, ui: &mut Ui) {
        let p = self.palette;
        ui.horizontal(|ui| {
            ui.label(RichText::new(ph::LOCK_KEY).font(theme::icon(16.0)).color(p.soft));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(self.t("Cifrado de extremo a extremo.", "End-to-end encrypted.")).font(theme::ui(px(11.5))).color(p.soft)).wrap());
        });
        ui.add_space(6.0);
    }

    /// "Turn off when unused": a few lengths, or never.
    fn idle_setting(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let es = self.spanish();
        let choices: [(u32, &str); 8] = [
            (5, "5 min"),
            (15, "15 min"),
            (30, "30 min"),
            (60, "1 h"),
            (120, "2 h"),
            (240, "4 h"),
            (480, "8 h"),
            (0, if es { "Nunca" } else { "Never" }),
        ];
        let current = self.ws.settings.mobile_idle_minutes;
        let label = choices.iter().find(|(m, _)| *m == current).map_or_else(|| format!("{current} min"), |(_, l)| (*l).to_owned());
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(ph::TIMER).font(theme::icon(15.0)).color(p.soft));
            ui.label(RichText::new(self.t("Apagar si no se usa durante", "Turn off when unused for")).font(theme::ui(px(11.0))).color(p.soft));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = widgets::pill(ui, &p, None, &label, true, true, None);
                egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_END).show(|ui| {
                    ui.set_width(150.0);
                    for (minutes, text) in choices {
                        let on = minutes == current;
                        let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 28.0), Sense::click());
                        if on || response.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), if on { p.accent_wash } else { p.hover });
                        }
                        ui.painter().text(egui::pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, text, theme::ui(px(11.5)), p.ink);
                        if on {
                            ui.painter().text(egui::pos2(rect.right() - 14.0, rect.center().y), Align2::CENTER_CENTER, ph::CHECK, theme::icon(13.0), p.ink);
                        }
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            chosen = Some(minutes);
                        }
                    }
                });
            });
        });
        if let Some(minutes) = chosen {
            self.ws.settings.mobile_idle_minutes = minutes;
            self.dirty = true;
        }
    }

    /// The phones signed in now, each with a button to sign it out.
    fn device_list(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let devices = self.mobile.devices();
        ui.horizontal(|ui| {
            let title = if self.spanish() {
                format!("DISPOSITIVOS CONECTADOS ({})", devices.len())
            } else {
                format!("SIGNED-IN DEVICES ({})", devices.len())
            };
            ui.label(RichText::new(title).font(theme::semibold(px(10.5))).color(p.faint));
            if devices.len() > 1 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let all = ui.add(egui::Label::new(RichText::new(self.t("Cerrar todas", "Sign all out")).font(theme::semibold(px(10.5))).color(p.red)).sense(Sense::click()));
                    if all.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.mobile.expel_all();
                        self.notify(self.t("Se cerró la sesión en todos los dispositivos.", "Every device was signed out."));
                    }
                });
            }
        });
        ui.add_space(4.0);
        if devices.is_empty() {
            ui.label(RichText::new(self.t("Ningún celular ha entrado todavía.", "No phone has signed in yet.")).font(theme::ui(px(11.0))).color(p.faint));
            return;
        }
        let mut expel = None;
        for device in &devices {
            egui::Frame::new()
                .fill(p.sunk)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(theme::R_MD))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ph::DEVICE_MOBILE).font(theme::icon(16.0)).color(p.soft));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&device.label).font(theme::semibold(px(11.5))).color(p.ink));
                            let ago = device.seen.elapsed().as_secs();
                            let seen = match (ago, self.spanish()) {
                                (0..=59, true) => "Activo ahora".to_owned(),
                                (0..=59, false) => "Active now".to_owned(),
                                (s, true) => format!("Visto hace {} min", s / 60),
                                (s, false) => format!("Seen {} min ago", s / 60),
                            };
                            ui.label(RichText::new(seen).font(theme::ui(px(10.0))).color(p.faint));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::text_button(ui, &p, self.t("Cerrar sesión", "Sign out"), false, Some(ph::SIGN_OUT)).clicked() {
                                expel = Some((device.id.clone(), device.label.clone()));
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
        if let Some((id, label)) = expel {
            self.mobile.expel(&id);
            self.notify(if self.spanish() { format!("Sesión cerrada en {label}.") } else { format!("{label} was signed out.") });
        }
    }
}

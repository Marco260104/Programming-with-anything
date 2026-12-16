//! The native window: custom top bar, project sidebar with several chats per project,
//! the timeline with the manual copy/paste exchange, the composer, files and terminal.

use crate::exchange::{PromptLanguage, PromptSkill};
use crate::flow::{self, ReplyOutcome, Step, StepState};
use crate::history::{Access, Chat, Phase, Project, Role, Store, Theme, Workspace, new_id, timestamp};
use crate::terminal::Terminal;
use crate::theme::{self, Palette, px};
use crate::widgets;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Layout, RichText, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, ViewportCommand,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use egui_phosphor::regular as ph;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

mod mobile_view;

const GITHUB_URL: &str = "https://github.com/Marco260104/Programming-with-anything";
const RELEASES_URL: &str = "https://github.com/Marco260104/Programming-with-anything/releases/latest";
const TELEGRAM_URL: &str = "https://t.me/programming_with_anything";

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Chat,
    Tools,
    Settings,
}

/// Tool steps of the reply being processed in the selected chat.
struct Review {
    project: String,
    chat: String,
    steps: Vec<Step>,
    running: Option<(usize, Receiver<(bool, String)>)>,
    initial_inspection: bool,
}

pub struct App {
    store: Option<Store>,
    ws: Workspace,
    palette: Palette,
    view: View,
    sidebar_open: bool,
    files_open: bool,
    terminal_open: bool,
    composer: String,
    plan_mode: bool,
    reply: String,
    review: Option<Review>,
    terminal: Terminal,
    md: CommonMarkCache,
    collapsed: HashSet<String>,
    renaming: Option<(String, String, String)>,
    renaming_project: Option<(String, String)>,
    prompt_open: bool,
    toast: Option<(String, Instant)>,
    search: String,
    searching: bool,
    file_preview: Option<(String, String)>,
    error: Option<String>,
    dirty: bool,
    /// Skills found on this PC and in the selected project, and which project they were scanned for.
    library: Vec<crate::skills::DiscoveredSkill>,
    library_for: Option<Option<PathBuf>>,
    skill_filter: String,
    /// The `/` skill menu in the composer: highlighted row, and the text it was dismissed for.
    slash_index: usize,
    slash_dismissed: Option<String>,
    splash: crate::splash::Splash,
    mobile: crate::mobile::MobileAccess,
    update_check: Option<Receiver<Result<Option<crate::updater::Staged>, String>>>,
    update_staged: Option<crate::updater::Staged>,
    update_message: String,
    next_update_check: Instant,
}

const TIMELINE_BATCH: usize = 24;

fn timeline_start(len: usize, expanded_start: Option<usize>) -> usize {
    let recent = len.saturating_sub(TIMELINE_BATCH);
    expanded_start.map_or(recent, |start| start.min(recent))
}

#[test]
fn expanded_history_keeps_its_first_message_when_results_arrive() {
    assert_eq!(timeline_start(3, None), 0);
    let first = timeline_start(180, None);
    assert_eq!(first, 156);
    let expanded = first.saturating_sub(TIMELINE_BATCH);
    assert_eq!(timeline_start(181, Some(expanded)), 132);
    assert_eq!(timeline_start(181, Some(0)), 0);
    assert_eq!(timeline_start(8, Some(expanded)), 0);
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        crate::mobile::sweep_orphans();
        let (store, mut ws, error) = match Store::open_default() {
            Ok(store) => match store.load() {
                Ok(ws) => (Some(store), ws, None),
                Err(error) => (Some(store), Workspace::default(), Some(error.to_string())),
            },
            Err(error) => (None, Workspace::default(), Some(error.to_string())),
        };
        for project in &mut ws.projects {
            for chat in &mut project.chats {
                if chat.phase == Phase::AwaitingReview && chat.pending_prompt.is_some() {
                    chat.phase = Phase::AwaitingResponse;
                }
            }
        }
        let palette = match ws.settings.theme {
            Theme::Light => theme::LIGHT,
            _ => theme::DARK,
        };
        theme::apply(&cc.egui_ctx, &palette);
        Self {
            store,
            ws,
            palette,
            view: View::Chat,
            sidebar_open: true,
            files_open: false,
            terminal_open: false,
            composer: String::new(),
            plan_mode: false,
            reply: String::new(),
            review: None,
            terminal: Terminal::default(),
            md: CommonMarkCache::default(),
            collapsed: HashSet::new(),
            renaming: None,
            renaming_project: None,
            prompt_open: false,
            toast: None,
            search: String::new(),
            searching: false,
            file_preview: None,
            error,
            dirty: false,
            library: Vec::new(),
            library_for: None,
            skill_filter: String::new(),
            slash_index: 0,
            slash_dismissed: None,
            splash: crate::splash::Splash::new(),
            mobile: crate::mobile::MobileAccess::default(),
            update_check: None,
            update_staged: None,
            update_message: String::new(),
            next_update_check: Instant::now(),
        }
    }

    // ---------- language ----------

    fn spanish(&self) -> bool {
        let lang = self.ws.settings.language.trim().to_ascii_lowercase();
        if lang.is_empty() {
            sys_locale::get_locale().is_some_and(|l| l.to_ascii_lowercase().starts_with("es"))
        } else {
            lang.starts_with("es")
        }
    }

    fn t(&self, es: &'static str, en: &'static str) -> &'static str {
        if self.spanish() { es } else { en }
    }

    fn prompt_language(&self) -> PromptLanguage {
        let lang = self.ws.settings.language.trim();
        if lang.is_empty() {
            PromptLanguage::from_locale(if self.spanish() { "es" } else { "en" })
        } else {
            PromptLanguage::from_locale(lang)
        }
    }

    // ---------- skills ----------

    /// Rescan installed skills when the selected project changes (or on request).
    fn refresh_skills(&mut self, force: bool) {
        let root = self.selected_project().map(|p| p.root.clone());
        if !force && self.library_for.as_ref() == Some(&root) {
            return;
        }
        self.library = crate::skills::discover(root.as_deref());
        self.library_for = Some(root);
    }

    /// Imported skills first, then the ones found on disk; one per name.
    fn all_skills(&self) -> Vec<(String, String, String)> {
        let mut all: Vec<(String, String, String)> = self
            .ws
            .skills
            .iter()
            .map(|s| (s.name.clone(), String::new(), s.content.clone()))
            .collect();
        for skill in &self.library {
            if !all.iter().any(|(name, ..)| name.eq_ignore_ascii_case(&skill.name)) {
                all.push((skill.name.clone(), skill.description.clone(), skill.content.clone()));
            }
        }
        all
    }

    // ---------- state helpers ----------

    fn save(&mut self) {
        if let Some(store) = &self.store
            && let Err(error) = store.save(&self.ws)
        {
            self.error = Some(error.to_string());
        }
        self.dirty = false;
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn selected_project(&self) -> Option<&Project> {
        let id = self.ws.selected_project.as_deref()?;
        self.ws.projects.iter().find(|p| p.id == id)
    }

    fn selected_chat(&self) -> Option<&Chat> {
        Self::active_chat(&self.ws)
    }

    fn active_chat(ws: &Workspace) -> Option<&Chat> {
        let project_id = ws.selected_project.as_deref()?;
        let id = ws.selected_chat.as_deref()?;
        ws.projects.iter().find(|p| p.id == project_id)?.chats.iter().find(|c| c.id == id)
    }

    fn chat_mut(&mut self, project: &str, chat: &str) -> Option<&mut Chat> {
        self.ws
            .projects
            .iter_mut()
            .find(|p| p.id == project)?
            .chats
            .iter_mut()
            .find(|c| c.id == chat)
    }

    fn project_root(&self, project: &str) -> Option<PathBuf> {
        self.ws.projects.iter().find(|p| p.id == project).map(|p| p.root.clone())
    }

    fn add_project(&mut self) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title(self.t("Elige una carpeta de proyecto", "Choose a project folder"))
            .pick_folder()
        else {
            return;
        };
        if let Some(existing) = self.ws.projects.iter().find(|p| p.root == folder) {
            self.ws.selected_project = Some(existing.id.clone());
            self.ws.selected_chat = None;
            return;
        }
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.display().to_string());
        let project = Project {
            id: new_id(),
            name,
            root: folder,
            ..Default::default()
        };
        self.ws.selected_project = Some(project.id.clone());
        self.ws.selected_chat = None;
        self.ws.projects.push(project);
        self.view = View::Chat;
        self.save();
    }

    /// A new, empty chat inside a project. Projects hold any number of chats.
    fn new_chat(&mut self, project: &str) {
        let Some(p) = self.ws.projects.iter_mut().find(|p| p.id == project) else { return };
        let now = timestamp();
        let chat = Chat {
            id: new_id(),
            created_at: now,
            updated_at: now,
            ..Default::default()
        };
        self.ws.selected_project = Some(project.to_owned());
        self.ws.selected_chat = Some(chat.id.clone());
        p.chats.insert(0, chat);
        self.collapsed.remove(project);
        self.review = None;
        self.reply.clear();
        self.view = View::Chat;
        self.save();
    }

    fn select_chat(&mut self, project: &str, chat: &str) {
        self.ws.selected_project = Some(project.to_owned());
        self.ws.selected_chat = Some(chat.to_owned());
        if self.review.as_ref().is_some_and(|r| r.chat != chat) {
            self.review = None;
        }
        self.reply.clear();
        self.prompt_open = false;
        self.view = View::Chat;
        self.save();
    }

    fn delete_chat(&mut self, project: &str, chat: &str) {
        if let Some(p) = self.ws.projects.iter_mut().find(|p| p.id == project) {
            p.chats.retain(|c| c.id != chat);
        }
        if self.ws.selected_chat.as_deref() == Some(chat) {
            self.ws.selected_chat = None;
            self.review = None;
        }
        self.save();
    }

    fn remove_project(&mut self, project: &str) {
        self.ws.projects.retain(|p| p.id != project);
        if self.ws.selected_project.as_deref() == Some(project) {
            self.ws.selected_project = None;
            self.ws.selected_chat = None;
            self.review = None;
        }
        self.save();
    }

    // ---------- the manual exchange ----------

    fn send(&mut self, ctx: &egui::Context) {
        let request = self.composer.trim().to_owned();
        if request.is_empty() {
            return;
        }
        let Some(project_id) = self.ws.selected_project.clone() else {
            self.notify(self.t("Primero agrega o elige una carpeta de proyecto.", "Add or choose a project folder first."));
            return;
        };
        let Some(packet) = self.begin_turn(&project_id, &request, self.plan_mode) else { return };
        let inspecting = packet.is_empty();
        if !inspecting { ctx.copy_text(packet); }
        self.composer.clear();
        self.plan_mode = false;
        if inspecting {
            self.notify(self.t("Inspeccionando el archivo para preparar el prompt.", "Inspecting the file to prepare the prompt."));
            return;
        }
        self.notify(self.t(
            "Prompt copiado. Pégalo en tu agente y trae su respuesta.",
            "Prompt copied. Paste it into your agent and bring back its reply.",
        ));
    }

    /// Start a request in the selected chat of `project_id` (a new chat when none is
    /// selected) and return the packet to copy. Shared by the composer and mobile access.
    fn begin_turn(&mut self, project_id: &str, request: &str, plan: bool) -> Option<String> {
        if request.is_empty() {
            return None;
        }
        if self.ws.selected_chat.is_none()
            || self.selected_chat().is_none()
        {
            self.new_chat(project_id);
        }
        let chat_id = self.ws.selected_chat.clone().unwrap_or_default();
        let root = self.project_root(project_id)?;
        let access = self.ws.settings.access;
        let language = self.prompt_language();
        let instructions = self.ws.settings.instructions.clone();
        self.refresh_skills(false);
        let skills_owned = self.all_skills();
        let skills: Vec<PromptSkill<'_>> = skills_owned
            .iter()
            .map(|(name, _, content)| PromptSkill { name, content })
            .collect();
        let chosen = crate::exchange::skills_for_request(request, None, &skills);
        let chat = self.chat_mut(project_id, &chat_id)?;
        let packet = flow::start_request(chat, &root, request, access, plan, language, &instructions, &chosen);
        let initial_action = crate::actions::rea_initial_action(request);
        if initial_action.is_some() { chat.phase = Phase::AwaitingReview; }
        self.reply.clear();
        self.review = initial_action.map(|action| Review { project: project_id.to_owned(), chat: chat_id, steps: vec![Step { action, state: StepState::Queued }], running: None, initial_inspection: true });
        self.prompt_open = false;
        self.save();
        Some(if self.review.is_some() { String::new() } else { packet.copy_text() })
    }

    fn process_reply(&mut self) {
        let reply = self.reply.trim().to_owned();
        self.apply_reply(&reply);
    }

    /// Read an agent reply into the selected chat. Shared by the reply box and mobile access.
    fn apply_reply(&mut self, reply: &str) {
        if reply.is_empty() {
            return;
        }
        let (Some(project), Some(chat_id)) = (self.ws.selected_project.clone(), self.ws.selected_chat.clone()) else { return };
        let access = self.ws.settings.access;
        let Some(chat) = self.chat_mut(&project, &chat_id) else { return };
        match flow::read_reply(chat, reply, access) {
            ReplyOutcome::Final => {
                self.review = None;
            }
            ReplyOutcome::Incomplete => {
                self.review = None;
                self.notify(self.t(
                    "La respuesta tenía un bloque de herramienta incompleto. Copia el aviso y envíalo al agente.",
                    "The reply had an incomplete tool block. Copy the notice and send it to the agent.",
                ));
            }
            ReplyOutcome::Steps(steps) => {
                self.review = Some(Review { project, chat: chat_id, steps, running: None, initial_inspection: false });
            }
        }
        self.reply.clear();
        self.save();
    }

    /// Advance the review: start the next runnable step, or finish when all are done.
    fn pump_review(&mut self, ctx: &egui::Context) {
        let Some(review) = self.review.as_mut() else { return };
        if let Some((index, rx)) = &review.running {
            match rx.try_recv() {
                Ok((ok, result)) => {
                    review.steps[*index].state = StepState::Done { ok, result };
                    review.running = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    review.steps[*index].state = StepState::Done { ok: false, result: "The tool stopped unexpectedly.".into() };
                    review.running = None;
                }
            }
        }
        // Steps run in the order the agent wrote them; an approval holds the rest.
        for index in 0..review.steps.len() {
            match review.steps[index].state {
                StepState::Done { .. } => continue,
                StepState::NeedsApproval | StepState::Running => return,
                StepState::Queued => {
                    let Some(root) = self
                        .ws
                        .projects
                        .iter()
                        .find(|p| p.id == review.project)
                        .map(|p| p.root.clone())
                    else {
                        return;
                    };
                    let action = review.steps[index].action.clone();
                    let (tx, rx) = mpsc::channel();
                    let repaint = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(flow::run_step(&root, &action));
                        repaint.request_repaint();
                    });
                    review.steps[index].state = StepState::Running;
                    review.running = Some((index, rx));
                    return;
                }
            }
        }
        // Every step is done: record results and prepare the next packet.
        let review = self.review.take().expect("review");
        let language = self.prompt_language();
        let access = self.ws.settings.access;
        if let Some(chat) = self.chat_mut(&review.project, &review.chat) {
            let packet = flow::finish_review(chat, &review.steps, language, access, review.initial_inspection);
            ctx.copy_text(packet);
        }
        self.notify(self.t(
            "Resultados listos y copiados. Pégalos en tu agente.",
            "Results ready and copied. Paste them into your agent.",
        ));
        self.save();
    }

    fn decide(&mut self, index: usize, approve: bool) {
        let skipped = self.t(
            "SKIPPED: The user chose not to run this step. Continue without it or explain what is needed.",
            "SKIPPED: The user chose not to run this step. Continue without it or explain what is needed.",
        );
        if let Some(review) = self.review.as_mut()
            && let Some(step) = review.steps.get_mut(index)
            && step.state == StepState::NeedsApproval
        {
            step.state = if approve {
                StepState::Queued
            } else {
                StepState::Done { ok: false, result: skipped.to_owned() }
            };
        }
    }

    fn approve_all(&mut self) {
        if let Some(review) = self.review.as_mut() {
            for step in &mut review.steps {
                if step.state == StepState::NeedsApproval {
                    step.state = StepState::Queued;
                }
            }
        }
    }

    fn cancel_turn(&mut self) {
        let (Some(project), Some(chat)) = (self.ws.selected_project.clone(), self.ws.selected_chat.clone()) else { return };
        if let Some(chat) = self.chat_mut(&project, &chat) {
            chat.phase = Phase::Draft;
            chat.pending_prompt = None;
        }
        self.review = None;
        self.reply.clear();
        self.save();
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.page.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_updates(ctx);
        self.terminal.poll(ctx);
        self.refresh_skills(false);
        self.serve_mobile(ctx);
        self.pump_review(ctx);
        self.top_bar(ctx);
        if self.sidebar_open {
            self.sidebar(ctx);
        }
        if self.files_open && self.view == View::Chat {
            self.files_panel(ctx);
        }
        if self.terminal_open && self.view == View::Chat {
            self.terminal_panel(ctx);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(self.palette.page))
            .show(ctx, |ui| match self.view {
                View::Chat => self.chat_view(ui),
                View::Tools => self.tools_view(ui),
                View::Settings => self.settings_view(ui),
            });
        self.mobile_dialog(ctx);
        self.toast_layer(ctx);
        self.splash.show(ctx, &self.palette);
        if self.dirty {
            self.save();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Close the tunnel and the local server with the window.
        self.mobile.stop();
        if let Some(update) = self.update_staged.take() {
            if let Err(error) = update.install() { eprintln!("Could not install update: {error}"); }
        }
    }
}

// ---------- top bar ----------

impl App {
    fn poll_updates(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.update_check.as_ref().and_then(|r| r.try_recv().ok()) {
            self.update_check = None;
            match result {
                Ok(Some(update)) => { self.update_staged = Some(update); self.update_message = self.t("Actualización descargada. Se instalará al cerrar la aplicación.", "Update downloaded. It will install when the application closes.").into(); }
                Ok(None) => self.update_message = self.t("La aplicación está actualizada.", "The application is up to date.").into(),
                Err(error) => self.update_message = format!("{} {error}", self.t("No se pudo actualizar:", "Could not update:")),
            }
        }
        if !cfg!(debug_assertions) && self.update_staged.is_none() && self.update_check.is_none() && Instant::now() >= self.next_update_check {
            let (tx, rx) = mpsc::channel();
            self.update_check = Some(rx);
            self.update_message = self.t("Buscando actualizaciones...", "Checking for updates...").into();
            self.next_update_check = Instant::now() + Duration::from_secs(6 * 60 * 60);
            let ctx = ctx.clone();
            std::thread::spawn(move || { let _ = tx.send(crate::updater::check()); ctx.request_repaint(); });
        }
        ctx.request_repaint_after(Duration::from_secs(60));
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        egui::TopBottomPanel::top("topbar")
            .exact_height(theme::TOPBAR_HEIGHT)
            .frame(egui::Frame::new().fill(p.page).inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                // The empty area drags the window; double-click maximizes, as in the title bar.
                let drag = ui.interact(full, Id::new("topbar-drag"), Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                }
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if widgets::icon_button(ui, &p, ph::SIDEBAR_SIMPLE, 36.0, self.t("Mostrar u ocultar la barra lateral", "Toggle sidebar")).clicked() {
                        self.sidebar_open = !self.sidebar_open;
                    }
                    let view = widgets::icon_button(ui, &p, ph::LIST, 36.0, self.t("Ver", "View"));
                    egui::Popup::menu(&view).show(|ui| {
                        ui.set_min_width(200.0);
                        if ui.button(self.t("Espacio de trabajo", "Workspace")).clicked() {
                            self.view = View::Chat;
                        }
                        if ui.button(self.t("Ajustes", "Settings")).clicked() {
                            self.view = View::Settings;
                        }
                        ui.separator();
                        if ui.button(self.t("Archivos", "Files")).clicked() {
                            self.files_open = !self.files_open;
                        }
                        if ui.button(self.t("Terminal", "Terminal")).clicked() {
                            self.terminal_open = !self.terminal_open;
                        }
                    });
                    ui.add_space(9.0);
                    ui.label(
                        RichText::new("Programming with anything")
                            .font(theme::bold(px(13.0)))
                            .color(p.ink)
                            .extra_letter_spacing(0.8),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("/").font(theme::ui(px(14.0))).color(p.faint));
                    ui.add_space(6.0);
                    let page = match self.view {
                        View::Chat => self.t("Espacio de trabajo", "Workspace"),
                        View::Tools => self.t("Herramientas", "Tools"),
                        View::Settings => self.t("Ajustes", "Settings"),
                    };
                    ui.label(RichText::new(page).font(theme::ui(px(14.0))).color(p.soft));
                });

                // Social links sit at the exact center of the bar.
                let center = egui::Rect::from_center_size(full.center(), egui::vec2(92.0, 44.0));
                let mut social = ui.new_child(egui::UiBuilder::new().max_rect(center).layout(Layout::left_to_right(Align::Center)));
                social.spacing_mut().item_spacing.x = 8.0;
                if widgets::icon_button_colored(&mut social, &p, ph::GITHUB_LOGO, 40.0, "GitHub", p.ink, false).clicked() {
                    open_url(GITHUB_URL);
                }
                let telegram = widgets::icon_button_colored(&mut social, &p, "", 40.0, "Telegram", p.telegram, false);
                social.painter().circle_filled(telegram.rect.center(), 11.0, p.telegram);
                social.painter().text(telegram.rect.center() + egui::vec2(-0.5, 0.5), Align2::CENTER_CENTER, egui_phosphor::fill::PAPER_PLANE_TILT, theme::icon_fill(13.0), Color32::WHITE);
                if telegram.clicked() {
                    open_url(TELEGRAM_URL);
                }

                // Panel toggles and window controls on the right.
                let right = egui::Rect::from_min_max(egui::pos2(full.right() - 400.0, full.top()), full.right_bottom());
                let mut tools = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)));
                tools.spacing_mut().item_spacing.x = 0.0;
                self.window_controls(&mut tools, ctx);
                tools.add_space(8.0);
                if widgets::icon_button_colored(&mut tools, &p, ph::SQUARE_SPLIT_HORIZONTAL, 34.0, self.t("Mostrar u ocultar panel derecho", "Toggle right panel"), p.soft, self.files_open).clicked() {
                    self.files_open = !self.files_open;
                }
                tools.add_space(2.0);
                if widgets::icon_button_colored(&mut tools, &p, ph::SQUARE_SPLIT_VERTICAL, 34.0, self.t("Mostrar u ocultar la terminal", "Toggle terminal"), p.soft, self.terminal_open).clicked() {
                    self.terminal_open = !self.terminal_open;
                }
                tools.add_space(10.0);
                self.mobile_button(&mut tools);
            });
    }

    fn window_controls(&self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        for (icon, tip, close) in [
            (ph::X, self.t("Cerrar", "Close"), true),
            (if maximized { ph::COPY_SIMPLE } else { ph::SQUARE }, self.t("Maximizar", "Maximize"), false),
            (ph::MINUS, self.t("Minimizar", "Minimize"), false),
        ] {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(52.0, theme::TOPBAR_HEIGHT), Sense::click());
            if response.hovered() {
                let fill = if close { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { p.hover };
                ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
            }
            let ink = if close && response.hovered() { Color32::WHITE } else { p.soft };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, theme::icon(16.0), ink);
            let response = response.on_hover_text(tip);
            if response.clicked() {
                match icon {
                    i if i == ph::X => ctx.send_viewport_cmd(ViewportCommand::Close),
                    i if i == ph::MINUS => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    _ => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                }
            }
        }
    }
}

// ---------- sidebar ----------

impl App {
    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        egui::SidePanel::left("sidebar")
            .exact_width(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(p.sunk).inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 12 }))
            .show(ctx, |ui| {
                ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
                // Brand row with refresh and search.
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    // The wordmark with the "WITH ANYTHING" slogan, in the theme's ink.
                    let wordmark = if p.dark {
                        egui::include_image!("../assets/wordmark-dark.png")
                    } else {
                        egui::include_image!("../assets/wordmark-light.png")
                    };
                    ui.add(egui::Image::new(wordmark).fit_to_exact_size(egui::vec2(130.0, 130.0 * 251.0 / 1200.0)))
                        .on_hover_text("Programming with anything");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if widgets::icon_button(ui, &p, ph::MAGNIFYING_GLASS, 28.0, self.t("Buscar chats", "Search chats")).clicked() {
                            self.searching = !self.searching;
                            if !self.searching {
                                self.search.clear();
                            }
                        }
                        if widgets::icon_button(ui, &p, ph::ARROWS_CLOCKWISE, 28.0, self.t("Actualizar proyectos y chats", "Refresh projects and chats")).clicked()
                            && let Some(store) = &self.store
                            && let Ok(ws) = store.load()
                        {
                            self.ws = ws;
                        }
                    });
                });
                ui.add_space(8.0);
                if self.searching {
                    let hint = self.t("Buscar chats…", "Search chats…");
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .margin(egui::vec2(8.0, 6.0)),
                    );
                    ui.add_space(6.0);
                }
                if widgets::row_button(ui, &p, ph::WRENCH, self.t("Herramientas", "Tools"), 34.0, self.view == View::Tools, false).clicked() {
                    self.view = View::Tools;
                }
                ui.add_space(6.0);
                let new_chat = widgets::row_button(ui, &p, ph::PLUS, self.t("Nuevo chat", "New chat"), 34.0, false, true);
                if new_chat.clicked() {
                    match self.ws.selected_project.clone() {
                        Some(project) => self.new_chat(&project),
                        None => self.add_project(),
                    }
                }
                ui.add_space(18.0);

                let footer_height = 84.0;
                let list_height = (ui.available_height() - footer_height).max(60.0);
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.project_list(ui));

                // Footer: support and settings.
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let settings = widgets::row_button(ui, &p, ph::GEAR, self.t("Ajustes", "Settings"), 34.0, self.view == View::Settings, false);
                    if settings.clicked() {
                        self.view = if self.view == View::Settings { View::Chat } else { View::Settings };
                    }
                    if widgets::row_button(ui, &p, ph::HAND_HEART, self.t("Apoya el proyecto", "Support the project"), 32.0, false, false).clicked() {
                        open_url(GITHUB_URL);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                });
            });
    }

    fn choose_rea_file(&mut self) {
        self.choose_rea_format(None);
    }

    fn choose_rea_format(&mut self, format: Option<(&str, &[&str])>) {
        let Some(root) = self.selected_project().map(|p| p.root.clone()) else {
            self.notify(self.t("Primero elige una carpeta de proyecto.", "Choose a project folder first."));
            return;
        };
        let mut dialog = rfd::FileDialog::new().set_directory(&root);
        if let Some((label, extensions)) = format {
            dialog = dialog.add_filter(label, extensions);
        }
        dialog = dialog.add_filter(self.t("Todos los archivos", "All files"), &["*"]);
        for &(label, extensions) in crate::actions::REA_FILTERS {
            if format.is_none_or(|(selected, _)| selected != label) {
                dialog = dialog.add_filter(label, extensions);
            }
        }
        let Some(file) = dialog.pick_file() else { return };
        match crate::actions::rea_target(&root, &file) {
            Ok(path) => {
                self.composer = crate::actions::rea_insert_target(&self.composer, &path);
                self.view = View::Chat;
            }
            Err(error) => self.notify(&error),
        }
    }

    fn tools_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(28.0);
            let width = (ui.available_width() - 48.0).clamp(120.0, 680.0);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.label(RichText::new(self.t("Herramientas", "Tools")).font(theme::semibold(px(19.0))).color(p.ink));
                    ui.add_space(8.0);
                    ui.label(RichText::new(self.t("Investiga archivos desde el chat con evidencia local.", "Investigate files from chat using local evidence.")).color(p.soft));
                    ui.add_space(18.0);
                    egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.line)).corner_radius(CornerRadius::same(theme::R_LG)).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                        ui.set_min_width((width - 38.0).max(80.0));
                        ui.label(RichText::new("REA (Beta)").font(theme::semibold(px(16.0))).color(p.ink));
                        ui.add_space(5.0);
                        ui.label(RichText::new(self.t("Basada en REA · licencia MIT", "Based on REA · MIT license")).color(p.faint));
                        ui.add_space(12.0);
                        ui.label(self.t("1. Escribe @rea en el chat o elige un formato aquí.", "1. Type @rea in chat or choose a format here."));
                        ui.add_space(6.0);
                        for &(label, extensions) in crate::actions::REA_FILTERS {
                            let [es, en] = crate::actions::rea_format_hint(label);
                            ui.horizontal_top(|ui| {
                                if ui.button(label).on_hover_text(extensions.join(" · ")).clicked() {
                                    self.choose_rea_format(Some((label, extensions)));
                                }
                                ui.add(egui::Label::new(RichText::new(self.t(es, en)).color(p.soft)).wrap());
                            });
                            ui.add_space(4.0);
                        }
                        ui.label(RichText::new(self.t("Para ejecutables sin extensión, elige Todos los archivos.", "For extensionless executables, select All files.")).color(p.soft));
                        ui.add_space(8.0);
                        ui.label(self.t("2. Elige un archivo. Revisa la ruta que aparece en el chat, añade una pregunta o elige una acción y envía el mensaje.", "2. Choose a file. Review the path in chat, add a question or select an action, then send."));
                        ui.add_space(6.0);
                        ui.label(self.t("3. Revisa el informe local. Para continuar con tu agente, copia el prompt y pega aquí su respuesta.", "3. Review the local report. To continue with your agent, copy the prompt and paste its reply here."));
                        ui.add_space(10.0);
                        ui.label(RichText::new(self.t("El análisis es parcial y no recupera automáticamente todo el código fuente.", "Analysis is partial and does not automatically recover all source code.")).color(p.soft));
                        ui.add_space(14.0);
                        if widgets::text_button(ui, &p, self.t("Elegir archivo", "Choose file"), true, Some(ph::FILE_PLUS)).clicked() { self.choose_rea_file(); }
                    });
                });
            });
        });
    }

    fn project_list(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let projects_open = !self.collapsed.contains("__projects");
        let (header, add) = widgets::section_header(ui, &p, self.t("Proyectos", "Projects"), projects_open);
        if header.clicked() {
            toggle(&mut self.collapsed, "__projects");
        }
        if add.on_hover_text(self.t("Agregar una carpeta de proyecto", "Add a project folder")).clicked() {
            self.add_project();
        }
        if !projects_open {
            return;
        }
        if self.ws.projects.is_empty() {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.label(RichText::new(self.t("Aún no hay proyectos.", "No projects yet.")).font(theme::ui(px(11.0))).color(p.faint));
            });
            return;
        }
        let needle = self.search.trim().to_lowercase();
        let mut action: Option<SidebarAction> = None;
        for project in &self.ws.projects {
            let open = !self.collapsed.contains(&project.id);
            let selected_project = self.ws.selected_project.as_deref() == Some(project.id.as_str());
            let is_renaming = self.renaming_project.as_ref().is_some_and(|(id, _)| id == &project.id);
            // Project row: folder, name, and hover actions.
            let width = ui.available_width();
            let (rect, row) = ui.allocate_exact_size(egui::vec2(width, 30.0), if is_renaming { Sense::hover() } else { Sense::click() });
            let hovered = ui.rect_contains_pointer(rect);
            if hovered {
                ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), p.sidebar_hover());
            }
            ui.painter().text(
                egui::pos2(rect.left() + 14.0, rect.center().y),
                Align2::CENTER_CENTER,
                if open { ph::FOLDER_OPEN } else { ph::FOLDER_SIMPLE },
                theme::icon(16.0),
                if selected_project { p.ink } else { p.soft },
            );
            let new_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 40.0, rect.center().y), Vec2::splat(24.0));
            let more_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(24.0));
            let new = ui.interact(new_rect, Id::new(("new", &project.id)), Sense::click());
            let more = ui.interact(more_rect, Id::new(("more", &project.id)), Sense::click());
            let name_width = width - 30.0 - if hovered { 56.0 } else { 0.0 };
            let name_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + 28.0, rect.top()), egui::vec2(name_width.max(40.0), rect.height()));
            if let Some((id, name)) = &mut self.renaming_project
                && id == &project.id
            {
                let edit_id = Id::new(("rename-project", &project.id));
                let edit = ui.put(name_rect, TextEdit::singleline(name).id(edit_id).desired_width(name_rect.width()));
                if !edit.has_focus() && !edit.lost_focus() {
                    edit.request_focus();
                }
                let enter = edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if edit.lost_focus() || enter {
                    action = Some(SidebarAction::FinishRenameProject);
                }
            } else {
                let name = ui.painter().layout(
                    project.name.clone(),
                    theme::semibold(px(12.0)),
                    if selected_project { p.ink } else { p.soft },
                    f32::INFINITY,
                );
                ui.painter().with_clip_rect(name_rect).galley(egui::pos2(name_rect.left(), rect.center().y - name.size().y / 2.0), name, p.ink);
            }
            if hovered || new.hovered() || more.hovered() {
                for (r, response, icon) in [(new_rect, &new, ph::NOTE_PENCIL), (more_rect, &more, ph::DOTS_THREE)] {
                    if response.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(theme::R_XS), p.hover);
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, theme::icon(15.0), if response.hovered() { p.ink } else { p.soft });
                }
                if new.on_hover_text(self.t("Nuevo chat en este proyecto", "New chat in this project")).clicked() {
                    action = Some(SidebarAction::NewChat(project.id.clone()));
                }
            }
            // Keep this call active after the pointer leaves the row. Otherwise egui
            // closes the popup before the pointer can reach its menu items.
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(190.0);
                if ui.button(self.t("Renombrar proyecto", "Rename project")).clicked() {
                    action = Some(SidebarAction::StartRenameProject(project.id.clone(), project.name.clone()));
                }
                if ui.button(self.t("Abrir en el explorador", "Reveal in file manager")).clicked() {
                    open_path(&project.root);
                }
                if ui.button(self.t("Quitar proyecto", "Remove project")).clicked() {
                    action = Some(SidebarAction::RemoveProject(project.id.clone()));
                }
            });
            if row.clicked() {
                action = Some(SidebarAction::ToggleProject(project.id.clone()));
            }
            row.on_hover_text(project.root.display().to_string());
            if !open {
                continue;
            }
            // The project's chats, newest first.
            let mut chats: Vec<&Chat> = project
                .chats
                .iter()
                .filter(|c| needle.is_empty() || c.title.to_lowercase().contains(&needle)
                    || c.messages.iter().any(|m| m.content.to_lowercase().contains(&needle)))
                .collect();
            chats.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
            if chats.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    ui.label(RichText::new(self.t("Sin chats todavía", "No chats yet")).font(theme::ui(px(11.0))).color(p.faint));
                });
            }
            for chat in chats {
                let selected = self.ws.selected_chat.as_deref() == Some(chat.id.as_str()) && selected_project;
                if let Some((pid, cid, text)) = &mut self.renaming
                    && pid == &project.id
                    && cid == &chat.id
                {
                    let edit = ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::vec2(8.0, 4.0)));
                    edit.request_focus();
                    if edit.lost_focus() {
                        action = Some(SidebarAction::FinishRename);
                    }
                    continue;
                }
                let (rect, row) = ui.allocate_exact_size(egui::vec2(width, 30.0), Sense::click());
                let hovered = ui.rect_contains_pointer(rect);
                if selected {
                    ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), p.hover);
                } else if hovered {
                    ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), p.sidebar_hover());
                }
                let title = if chat.title.trim().is_empty() { self.t("Nuevo chat", "New chat").to_owned() } else { chat.title.clone() };
                let ink = if selected { p.ink } else { p.soft };
                let waiting = chat.phase != Phase::Draft;
                let text_left = rect.left() + 30.0;
                let right_room = if hovered { 56.0 } else { 44.0 };
                let clip = egui::Rect::from_min_max(egui::pos2(text_left, rect.top()), egui::pos2(rect.right() - right_room, rect.bottom()));
                let galley = ui.painter().layout_no_wrap(title, theme::ui(px(12.0)), ink);
                ui.painter().with_clip_rect(clip).galley(egui::pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, ink);
                if waiting {
                    ui.painter().circle_filled(egui::pos2(rect.left() + 18.0, rect.center().y), 3.0, p.green);
                }
                if hovered {
                    let del_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(24.0));
                    let ren_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 40.0, rect.center().y), Vec2::splat(24.0));
                    let del = ui.interact(del_rect, Id::new(("del", &chat.id)), Sense::click());
                    let ren = ui.interact(ren_rect, Id::new(("ren", &chat.id)), Sense::click());
                    for (r, response, icon) in [(del_rect, &del, ph::TRASH), (ren_rect, &ren, ph::PENCIL_SIMPLE)] {
                        if response.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(theme::R_XS), p.raise);
                        }
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, theme::icon(14.0), if response.hovered() { p.ink } else { p.soft });
                    }
                    if del.on_hover_text(self.t("Eliminar chat", "Delete chat")).clicked() {
                        action = Some(SidebarAction::DeleteChat(project.id.clone(), chat.id.clone()));
                    } else if ren.on_hover_text(self.t("Renombrar", "Rename")).clicked() {
                        action = Some(SidebarAction::StartRename(project.id.clone(), chat.id.clone(), chat.title.clone()));
                    } else if row.clicked() {
                        action = Some(SidebarAction::Select(project.id.clone(), chat.id.clone()));
                    }
                } else {
                    let age = relative_time(chat.updated_at, self.spanish());
                    ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, age, theme::ui(px(10.0)), p.faint);
                    if row.clicked() {
                        action = Some(SidebarAction::Select(project.id.clone(), chat.id.clone()));
                    }
                }
            }
            ui.add_space(4.0);
        }
        match action {
            Some(SidebarAction::ToggleProject(id)) => {
                self.ws.selected_project = Some(id.clone());
                toggle(&mut self.collapsed, &id);
            }
            Some(SidebarAction::NewChat(id)) => self.new_chat(&id),
            Some(SidebarAction::RemoveProject(id)) => self.remove_project(&id),
            Some(SidebarAction::StartRenameProject(id, name)) => self.renaming_project = Some((id, name)),
            Some(SidebarAction::FinishRenameProject) => {
                if let Some((id, name)) = self.renaming_project.take()
                    && !name.trim().is_empty()
                    && let Some(project) = self.ws.projects.iter_mut().find(|project| project.id == id)
                {
                    project.name = name.trim().to_owned();
                    self.dirty = true;
                }
            }
            Some(SidebarAction::Select(project, chat)) => self.select_chat(&project, &chat),
            Some(SidebarAction::DeleteChat(project, chat)) => self.delete_chat(&project, &chat),
            Some(SidebarAction::StartRename(project, chat, title)) => self.renaming = Some((project, chat, title)),
            Some(SidebarAction::FinishRename) => {
                if let Some((project, chat, title)) = self.renaming.take()
                    && let Some(chat) = self.chat_mut(&project, &chat)
                {
                    chat.title = title.trim().to_owned();
                    self.dirty = true;
                }
            }
            None => {}
        }
    }
}

enum SidebarAction {
    ToggleProject(String),
    NewChat(String),
    RemoveProject(String),
    StartRenameProject(String, String),
    FinishRenameProject,
    Select(String, String),
    DeleteChat(String, String),
    StartRename(String, String, String),
    FinishRename,
}

// ---------- chat view ----------

impl App {
    fn chat_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let has_messages = self.selected_chat().is_some_and(|c| !c.messages.is_empty() || c.pending_prompt.is_some());
        let width = ui.available_width();
        let column = (width - 48.0).clamp(120.0, theme::COMPOSER_MAX_WIDTH);
        if !has_messages {
            // Empty state: centered title and composer, as in the Electron welcome view.
            let vertical_space = if ui.available_height() < 520.0 {
                8.0
            } else {
                (ui.available_height() * 0.5 - 110.0).max(24.0)
            };
            ui.add_space(vertical_space);
            ui.vertical_centered(|ui| {
                let title = if self.ws.projects.is_empty() {
                    self.t("Agrega una carpeta para empezar", "Add a folder to get started")
                } else {
                    self.t("¿En qué deberíamos trabajar?", "What should we work on?")
                };
                ui.label(RichText::new(title).font(theme::semibold(px(17.0))).color(p.ink));
            });
            ui.add_space(22.0);
            self.composer_block(ui, column.min(600.0));
            if self.ws.projects.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    if widgets::text_button(ui, &p, self.t("Agregar carpeta de proyecto", "Add project folder"), true, Some(ph::FOLDER_PLUS)).clicked() {
                        self.add_project();
                    }
                });
            }
            return;
        }
        let composer_height = 190.0;
        let timeline_height = (ui.available_height() - composer_height).max(1.0);
        egui::ScrollArea::vertical()
            .id_salt(("timeline", self.ws.selected_chat.clone()))
            .max_height(timeline_height)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add_space(24.0);
                let side = ((ui.available_width() - column) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(column);
                        self.timeline(ui);
                    });
                });
                ui.add_space(24.0);
            });
        self.composer_block(ui, column);
    }

    fn timeline(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let Some(chat) = Self::active_chat(&self.ws) else { return };
        let es = self.spanish();
        let mut selection = None;
        let limit_id = Id::new(("timeline-start", &chat.id));
        let expanded = ui.data(|data| data.get_temp::<usize>(limit_id));
        let start = timeline_start(chat.messages.len(), expanded);
        if start > 0 {
            let label = if es { format!("Mostrar mensajes anteriores ({start})") } else { format!("Show earlier messages ({start})") };
            if ui.button(label).clicked() {
                ui.data_mut(|data| data.insert_temp(limit_id, start.saturating_sub(TIMELINE_BATCH)));
                ui.ctx().request_repaint();
            }
            ui.add_space(12.0);
        }
        if expanded.is_some() && ui.button(self.t("Solo recientes", "Recent only")).clicked() {
            ui.data_mut(|data| data.remove::<usize>(limit_id));
            ui.scroll_to_cursor(Some(Align::Min));
        }
        for (offset, message) in chat.messages[start..].iter().enumerate() {
            match message.role {
                Role::User => {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let max = ui.available_width() * 0.78;
                        egui::Frame::new()
                            .fill(p.raise)
                            .corner_radius(CornerRadius::same(theme::R_LG + 4))
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.set_max_width(max.max(40.0));
                                ui.add(egui::Label::new(RichText::new(&message.content).font(theme::ui(px(14.0))).color(p.ink)).wrap());
                            });
                    });
                    ui.add_space(18.0);
                }
                Role::Assistant => {
                    ui.scope(|ui| {
                        ui.style_mut().text_styles.insert(egui::TextStyle::Body, theme::ui(px(14.0)));
                        ui.style_mut().text_styles.insert(egui::TextStyle::Heading, theme::semibold(px(17.0)));
                        ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, theme::mono(px(12.0)));
                        CommonMarkViewer::new().show(ui, &mut self.md, &message.content);
                    });
                    ui.add_space(18.0);
                }
                Role::Tool => {
                    ui.push_id((&chat.id, start + offset), |ui| {
                        let result_id = Id::new(("decoded-tool-result", &message.content));
                        let result = ui.data_mut(|data| {
                            data.get_temp::<std::sync::Arc<Option<(String, String)>>>(result_id)
                                .unwrap_or_else(|| {
                                    let result = std::sync::Arc::new(flow::stored_result(&message.content));
                                    if message.content.len() <= 64 * 1024 {
                                        data.insert_temp(result_id, result.clone());
                                    }
                                    result
                                })
                        });
                        if let Some((name, content)) = result.as_ref() {
                            let preview_id = Id::new(("rea-preview", &name, &content));
                            let preview = ui.data_mut(|data| data.get_temp::<Option<crate::rea::method_view::Preview>>(preview_id))
                                .unwrap_or_else(|| {
                                    let value = crate::rea::method_view::preview(&name, &content);
                                    ui.data_mut(|data| data.insert_temp(preview_id, value.clone()));
                                    value
                                });
                            use crate::rea::method_view::PreviewKind;
                            let native = preview.as_ref().is_some_and(|view| view.kind == PreviewKind::Assembly);
                            let mut targets = Vec::new();
                            if let Some(view) = preview {
                                targets = view.targets;
                                let kind = match view.kind {
                                    PreviewKind::Dependencies => self.t("Bibliotecas declaradas", "Declared libraries"),
                                    PreviewKind::Firmware => self.t("Firmware · CRC32 sin verificación de firma", "Firmware · CRC32 without signature verification"),
                                    PreviewKind::BootLayout => self.t("Secciones de la imagen de arranque", "Boot image sections"),
                                    PreviewKind::Linux => self.t("Lanzador de Linux", "Linux launcher"),
                                    PreviewKind::Windows => self.t("Versión declarada · Firma sin verificar", "Declared version · Signature unverified"),
                                    PreviewKind::RuntimeModules => self.t("Módulos cargados en el momento de la consulta", "Modules loaded at capture time"),
                                    PreviewKind::DexSearch => self.t("DEX · Coincidencias / métodos revisados · … pendiente · × error", "DEX · Matches / methods scanned · … pending · × error"),
                                    PreviewKind::Android => self.t("Manifiesto · Permisos solicitados", "Manifest · Requested permissions"),
                                    PreviewKind::AndroidResource => self.t("Valor del recurso en el dispositivo", "Resource value on the device"),
                                    PreviewKind::MachO => self.t("Arquitecturas · LC indica comandos de carga", "Architectures · LC denotes load commands"),
                                    PreviewKind::Bundle => self.t("Info.plist · Las declaraciones no prueban el uso de permisos", "Info.plist · Declarations do not prove permission use"),
                                    PreviewKind::Source => self.t("Código fuente", "Source code"),
                                    PreviewKind::Assembly => self.t("Ensamblador", "Assembly"),
                                    PreviewKind::Pseudo => self.t("Pseudocódigo", "Pseudocode"),
                                    PreviewKind::Instructions => self.t("Instrucciones DEX", "DEX instructions"),
                                    PreviewKind::Idmap => self.t("Recursos · Prioridad sin verificar", "Resources · Priority unverified"),
                                    PreviewKind::Package => self.t("Paquete JavaScript", "JavaScript package"),
                                };
                                ui.label(RichText::new(view.title).font(theme::semibold(px(13.0))).color(p.ink));
                                if let Some(refs) = view.references {
                                    let label = self.t("Referencias en este archivo", "References in this file");
                                    ui.label(RichText::new(format!("{label} · {refs}")).color(p.soft));
                                }
                                if let Some(code) = view.register_code {
                                    ui.horizontal(|ui| {
                                        ui.label(self.t("Pseudocódigo de registros", "Register pseudocode"));
                                        if widgets::text_button(ui, &p, self.t("Copiar", "Copy"), false, Some(ph::COPY)).clicked() {
                                            ui.ctx().copy_text(code.clone());
                                        }
                                    });
                                    ui.add(egui::Label::new(RichText::new(code).font(theme::mono(px(12.0))).color(p.ink)).wrap());
                                }
                                ui.horizontal(|ui| {
                                    ui.label(kind);
                                    if view.partial { ui.label(self.t("Parcial", "Partial")); }
                                    if widgets::text_button(ui, &p, self.t("Copiar", "Copy"), false, Some(ph::COPY)).clicked() {
                                        ui.ctx().copy_text(view.text.clone());
                                    }
                                });
                                egui::Frame::new().fill(p.sunk).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                        ui.add(egui::Label::new(RichText::new(view.text).font(theme::mono(px(12.0))).color(p.ink)).wrap());
                                    });
                                });
                            }
                            let cache = Id::new(("rea-methods", &name, &content));
                            let mut choices = ui.data_mut(|data| data.get_temp::<Vec<crate::actions::MethodChoice>>(cache))
                                .unwrap_or_else(|| {
                                    let items = crate::actions::method_choices(&name, &content);
                                    ui.data_mut(|data| data.insert_temp(cache, items.clone()));
                                    items
                                });
                            choices.append(&mut targets);
                            if !choices.is_empty() {
                                ui.label(if choices[0].kind == "bundle_executable" { self.t("Inspeccionar ejecutable", "Inspect executable") } else if matches!(choices[0].kind, "call" | "construct" | "reference" | "write" | "read_write" | "declaration" | "previous_refs" | "next_refs") { self.t("Referencias en este archivo", "References in this file") } else if choices[0].kind.ends_with("_excerpt") { self.t("Código fuente", "Source code") } else if name == "inspect_javascript" { self.t("Elige una declaración o módulo", "Choose a declaration or module") } else if native { self.t("Bloques de código relacionados", "Related code blocks") }
                                    else { self.t("Elige un método o continúa la búsqueda", "Choose a method or continue searching") });
                                egui::ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                                    for choice in choices {
                                        let label = match choice.kind {
                                            "call" => format!("{} · {}", self.t("Llamada", "Call"), choice.label),
                                            "construct" => format!("{} · {}", self.t("Instancia", "Instance"), choice.label),
                                            "reference" => format!("{} · {}", self.t("Uso", "Usage"), choice.label),
                                            "write" => format!("{} · {}", self.t("Escritura", "Write"), choice.label),
                                            "read_write" => format!("{} · {}", self.t("Lectura y escritura", "Read and write"), choice.label),
                                            "address" => format!("{} {}", self.t("Abrir bloque", "Open block"), choice.label),
                                            "declaration" => format!("{} · {}", self.t("Volver a la declaración", "Back to declaration"), choice.label),
                                            "previous_refs" => format!("{} · {}", self.t("Usos anteriores", "Previous uses"), choice.label),
                                            "next_refs" => format!("{} · {}", self.t("Más usos", "More uses"), choice.label),
                                            "previous_excerpt" => format!("{} · {}", self.t("Fragmento anterior", "Previous excerpt"), choice.label),
                                            "next_excerpt" => format!("{} · {}", self.t("Siguiente fragmento", "Next excerpt"), choice.label),
                                            "module" => format!("{} · {}", self.t("Abrir módulo", "Open module"), choice.label),
                                            "dex_caller" => format!("{} · {}", self.t("Abrir origen", "Open caller"), choice.label),
                                            "dex_call" => format!("{} · {}", self.t("Llamada declarada", "Declared call"), choice.label),
                                            "launcher" => format!("{} · {}", self.t("Métodos de inicio", "Launcher methods"), choice.label),
                                            "browse" | "next" if choice.label.is_empty() => if choice.kind == "browse" { self.t("Ver métodos", "Browse methods").to_owned() } else { self.t("Más resultados", "More results").to_owned() },
                                            "browse" => format!("{} · {}", self.t("Ver métodos", "Browse methods"), choice.label),
                                            "next" => format!("{} · {}", self.t("Más resultados", "More results"), choice.label),
                                            "dex_batch" => format!("{} · {}", self.t("Siguiente grupo", "Next batch"), choice.label),
                                            "pending" => format!("{} · {}", self.t("Buscar en", "Search in"), choice.label),
                                            _ => choice.label,
                                        };
                                        if ui.button(label).on_hover_text(choice.command.trim()).clicked() {
                                            selection = Some(choice.command);
                                        }
                                    }
                                });
                            }
                            self.tool_row(ui, &name, &content, es);
                        }
                    });
                }
            }
        }
        let plan_ready = flow::plan_ready(chat);
        if let Some(command) = selection {
            if self.composer.trim().is_empty() {
                self.composer = command;
                self.focus_composer_end(ui.ctx(), Id::new("composer-input"));
                self.notify(self.t("Pulsa Enviar para abrir la opción elegida.", "Press Send to open the selected option."));
            } else {
                self.notify(self.t("Guarda o borra tu borrador antes de elegir.", "Save or clear your draft before choosing."));
            }
        }
        if plan_ready
            && widgets::text_button(ui, &p, self.t("Aprobar y ejecutar plan", "Approve and execute plan"), true, Some(ph::CHECK)).clicked()
            && let Some(project) = self.ws.selected_project.clone()
        {
            let request = flow::plan_approval(es);
            if let Some(packet) = self.begin_turn(&project, request, false) {
                ui.ctx().copy_text(packet);
                self.notify(self.t("Plan aprobado. Prompt copiado para continuar.", "Plan approved. Prompt copied to continue."));
            }
        }
        // A reply under review: each tool step with Approve / Skip where needed.
        if self.review.as_ref().is_some_and(|r| Some(&r.chat) == self.ws.selected_chat.as_ref()) {
            self.review_card(ui);
        } else if let Some(chat) = self.selected_chat()
            && chat.phase == Phase::AwaitingResponse
            && chat.pending_prompt.is_some()
        {
            self.exchange_card(ui);
        }
    }

    fn tool_row(&self, ui: &mut Ui, name: &str, content: &str, es: bool) {
        let p = self.palette;
        let failed = content.starts_with("SKIPPED") || content.starts_with("READ_ONLY") || content.contains("Exit code: 1");
        let icon = match name {
            "read" => ph::FILE_TEXT,
            "find" => ph::MAGNIFYING_GLASS,
            "inspect_binary" => ph::WRENCH,
            "search_binary_strings" => ph::MAGNIFYING_GLASS,
            "inspect_javascript" => ph::FILE_CODE,
            "apply_patch" => ph::PENCIL_SIMPLE_LINE,
            "exec_command" => ph::TERMINAL_WINDOW,
            "update_plan" => ph::LIST_CHECKS,
            _ => ph::WRENCH,
        };
        let label = match (name, es) {
            ("read", true) => "Leído",
            ("read", false) => "Read",
            ("find", true) => "Búsqueda",
            ("find", false) => "Searched",
            ("inspect_binary", true) => "Inspección de binario",
            ("inspect_binary", false) => "Binary inspection",
            ("search_binary_strings", true) => "Búsqueda de cadenas",
            ("search_binary_strings", false) => "String search",
            ("inspect_javascript", true) => "Inspección de JavaScript",
            ("inspect_javascript", false) => "JavaScript inspection",
            ("apply_patch", true) => "Edición",
            ("apply_patch", false) => "Edited",
            ("exec_command", true) => "Comando",
            ("exec_command", false) => "Ran command",
            ("update_plan", true) => "Plan",
            ("update_plan", false) => "Plan",
            _ => name,
        };
        let inspection = matches!(name, "inspect_binary" | "inspect_javascript" | "search_binary_strings");
        let title = if inspection && content.trim_start().starts_with('{') {
            self.t("Informe técnico completo", "Full technical report").to_owned()
        } else {
            format!("{label} · {}", truncate(content.lines().next().unwrap_or_default(), 90))
        };
        egui::CollapsingHeader::new(
            RichText::new(format!("{icon}  {title}"))
                .font(theme::ui(px(13.0) * 0.88))
                .color(if failed { p.red } else { p.soft }),
        )
        .id_salt(Id::new(content).with(name))
        .show(ui, |ui| {
            egui::Frame::new()
                .fill(p.sunk)
                .corner_radius(CornerRadius::same(theme::R_SM))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    let page_id = ui.id().with("rea-report-page");
                    let pages = crate::rea::report_pages::count(content);
                    let mut page = ui.data_mut(|data| data.get_temp::<usize>(page_id)).unwrap_or(0).min(pages - 1);
                    if inspection {
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(page > 0, egui::Button::new(self.t("Anterior", "Previous"))).clicked() { page -= 1; }
                            ui.label(format!("{} / {pages}", page + 1));
                            if ui.add_enabled(page + 1 < pages, egui::Button::new(self.t("Siguiente", "Next"))).clicked() { page += 1; }
                            if ui.button(self.t("Copiar informe completo", "Copy full report")).clicked() {
                                ui.ctx().copy_text(content.to_owned());
                            }
                        });
                        ui.data_mut(|data| data.insert_temp(page_id, page));
                    }
                    let displayed = if inspection {
                        crate::rea::report_pages::page(content, page).unwrap_or_default().to_owned()
                    } else { truncate(content, 20_000) };
                    egui::ScrollArea::vertical().id_salt(page_id.with(page)).max_height(260.0).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(displayed).font(theme::mono(px(11.0))).color(p.soft)).wrap());
                    });
                });
        });
        ui.add_space(4.0);
    }

    /// The copy-this-prompt card and the box where the agent's reply is pasted.
    fn exchange_card(&mut self, ui: &mut Ui) {
        let Some(prompt) = self.selected_chat().and_then(|c| c.pending_prompt.as_deref()) else { return };
        let chars = prompt.chars().count();
        let p = self.palette;
        ui.add_space(8.0);
        widgets::card_frame(&p, theme::R_LG).show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::CLIPBOARD_TEXT).font(theme::icon(18.0)).color(p.ink));
                ui.vertical(|ui| {
                    ui.label(RichText::new(self.t("Prompt listo para tu agente", "Prompt ready for your agent")).font(theme::semibold(px(13.0))).color(p.ink));
                    let size = format!("{} {}", chars, self.t("caracteres · instrucciones, árbol del proyecto y tu petición", "characters · instructions, project tree and your request"));
                    ui.label(RichText::new(size).font(theme::ui(px(11.0))).color(p.faint));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::text_button(ui, &p, self.t("Copiar prompt", "Copy prompt"), true, Some(ph::COPY)).clicked() {
                        if let Some(prompt) = self.selected_chat().and_then(|c| c.pending_prompt.as_ref()) {
                            ui.ctx().copy_text(prompt.clone());
                        }
                        self.notify(self.t("Prompt copiado.", "Prompt copied."));
                    }
                    let label = if self.prompt_open { self.t("Ocultar", "Hide") } else { self.t("Ver", "View") };
                    if widgets::text_button(ui, &p, label, false, Some(ph::EYE)).clicked() {
                        self.prompt_open = !self.prompt_open;
                    }
                });
            });
            if self.prompt_open && let Some(prompt) = self.selected_chat().and_then(|c| c.pending_prompt.as_deref()) {
                ui.add_space(8.0);
                egui::Frame::new().fill(p.sunk).corner_radius(CornerRadius::same(theme::R_SM)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(prompt).font(theme::mono(px(11.0))).color(p.soft)).wrap());
                    });
                });
            }
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(RichText::new(self.t("Respuesta del agente", "Agent reply")).font(theme::semibold(px(12.0))).color(p.soft));
            ui.add_space(4.0);
            let hint = self.t("Pega aquí la respuesta completa del agente…", "Paste the agent's whole reply here…");
            egui::Frame::new()
                .fill(p.sunk)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(theme::R_MD))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("reply-scroll").max_height(220.0).show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut self.reply)
                                .font(theme::mono(px(11.5)))
                                .hint_text(hint)
                                .desired_rows(5)
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::text_button(ui, &p, self.t("Procesar respuesta", "Process reply"), true, Some(ph::ARROW_BEND_DOWN_LEFT)).clicked() {
                    self.process_reply();
                }
                if widgets::text_button(ui, &p, self.t("Pegar", "Paste"), false, Some(ph::CLIPBOARD)).clicked()
                    && let Ok(mut clipboard) = arboard::Clipboard::new()
                    && let Ok(text) = clipboard.get_text()
                {
                    self.reply = text;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::text_button(ui, &p, self.t("Cancelar turno", "Cancel turn"), false, None).clicked() {
                        self.cancel_turn();
                    }
                });
            });
        });
        ui.add_space(12.0);
    }

    fn review_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let es = self.spanish();
        let Some(review) = self.review.as_ref() else { return };
        let steps: Vec<(usize, String, String, StepState)> = review
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| (i, flow::step_title(&s.action, es), s.action.description(), s.state.clone()))
            .collect();
        let waiting = steps.iter().filter(|s| s.3 == StepState::NeedsApproval).count();
        let mut decisions: Vec<(usize, bool)> = Vec::new();
        let mut approve_all = false;
        ui.add_space(8.0);
        widgets::card_frame(&p, theme::R_LG).show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::SHIELD_CHECK).font(theme::icon(18.0)).color(p.ink));
                let title = if waiting > 0 {
                    self.t("El agente quiere hacer cambios", "The agent wants to make changes")
                } else {
                    self.t("Ejecutando acciones del agente", "Running the agent's actions")
                };
                ui.label(RichText::new(title).font(theme::semibold(px(13.0))).color(p.ink));
                if waiting > 1 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::text_button(ui, &p, self.t("Aprobar todo", "Approve all"), true, Some(ph::CHECKS)).clicked() {
                            approve_all = true;
                        }
                    });
                }
            });
            ui.add_space(8.0);
            for (index, title, detail, state) in &steps {
                egui::Frame::new()
                    .fill(p.sunk)
                    .corner_radius(CornerRadius::same(theme::R_MD))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width().max(1.0));
                        ui.horizontal(|ui| {
                            let (icon, color) = match state {
                                StepState::Queued => (ph::CLOCK, p.faint),
                                StepState::NeedsApproval => (ph::HAND, p.ink),
                                StepState::Running => (ph::SPINNER_GAP, p.soft),
                                StepState::Done { ok: true, .. } => (ph::CHECK_CIRCLE, p.green),
                                StepState::Done { ok: false, .. } => (ph::X_CIRCLE, p.red),
                            };
                            ui.label(RichText::new(icon).font(theme::icon(16.0)).color(color));
                            ui.label(RichText::new(truncate(title, 120)).font(theme::ui(px(12.0))).color(p.ink));
                            if *state == StepState::NeedsApproval {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::text_button(ui, &p, self.t("Omitir", "Skip"), false, None).clicked() {
                                        decisions.push((*index, false));
                                    }
                                    if widgets::text_button(ui, &p, self.t("Aprobar", "Approve"), true, Some(ph::CHECK)).clicked() {
                                        decisions.push((*index, true));
                                    }
                                });
                            }
                        });
                        if *state == StepState::NeedsApproval && !detail.is_empty() {
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical().id_salt(("detail", index)).max_height(220.0).show(ui, |ui| {
                                patch_view(ui, &p, detail);
                            });
                        }
                        if let StepState::Done { result, .. } = state {
                            ui.label(RichText::new(truncate(result.lines().next().unwrap_or_default(), 140)).font(theme::mono(px(10.5))).color(p.faint));
                        }
                    });
                ui.add_space(6.0);
            }
        });
        for (index, approve) in decisions {
            self.decide(index, approve);
        }
        if approve_all {
            self.approve_all();
        }
        ui.add_space(12.0);
    }

    fn composer_block(&mut self, ui: &mut Ui, column: f32) {
        let column = column.max(120.0);
        let p = self.palette;
        let side = ((ui.available_width() - column) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(column);
                egui::Frame::new()
                    .fill(p.card)
                    .stroke(Stroke::new(1.0_f32, p.composer_edge()))
                    .corner_radius(CornerRadius::same(theme::COMPOSER_RADIUS))
                    .inner_margin(egui::Margin { left: 0, right: 0, top: 12, bottom: 0 })
                    .show(ui, |ui| {
                        ui.set_width(column);
                        // Text area.
                        ui.horizontal(|ui| {
                            ui.add_space(18.0);
                            let input_id = Id::new("composer-input");
                            let matches = self.slash_matches();
                            // Stay open while a row of the menu is being pressed, which moves focus away.
                            let over_menu = ui.data(|d| d.get_temp::<egui::Rect>(Id::new("slash-menu-rect")))
                                .zip(ui.input(|i| i.pointer.interact_pos()))
                                .is_some_and(|(rect, pos)| rect.contains(pos));
                            let menu_open = !matches.is_empty() && (ui.memory(|m| m.has_focus(input_id)) || over_menu);
                            // While the "/" menu is open, the arrows, Tab and Escape drive the menu.
                            let (mut up, mut down, mut tab, mut escape) = (false, false, false, false);
                            if menu_open {
                                ui.input_mut(|i| {
                                    up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
                                    down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                                    tab = i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
                                    escape = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
                                });
                                if up {
                                    self.slash_index = (self.slash_index + matches.len() - 1) % matches.len();
                                }
                                if down {
                                    self.slash_index = (self.slash_index + 1) % matches.len();
                                }
                                if escape {
                                    self.slash_dismissed = Some(self.composer.clone());
                                }
                            }
                            let hint = RichText::new(self.t("Pregunta lo que quieras... Usa @rea para investigar", "Ask anything... Use @rea to investigate")).color(p.faint);
                            let edit = TextEdit::multiline(&mut self.composer)
                                .id(input_id)
                                .font(theme::ui(px(13.0)))
                                .hint_text(hint)
                                .frame(false)
                                .desired_rows(1)
                                .desired_width((column - 36.0).max(40.0))
                                .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter));
                            let input_height = (ui.available_height() * 0.22).clamp(72.0, 168.0);
                            let response = ui.add_sized(
                                egui::vec2((column - 36.0).max(40.0), input_height),
                                edit,
                            );
                            if response.changed() {
                                self.slash_index = 0;
                            }
                            let enter = response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                            if menu_open && !escape {
                                let index = self.slash_index.min(matches.len() - 1);
                                let picked = self.slash_menu(ui, response.rect, &matches, index);
                                if let Some(name) = picked.or_else(|| (enter || tab).then(|| matches[index].0.clone())) {
                                    self.insert_skill(ui.ctx(), input_id, &name);
                                }
                            } else if enter {
                                self.send(ui.ctx());
                            }
                        });
                        ui.add_space(6.0);
                        if let Some(target) = crate::actions::rea_command_target(&self.composer).map(str::to_owned) {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(10.0);
                                if ui.button(self.t("Cambiar archivo", "Change file")).clicked() {
                                    self.choose_rea_file();
                                }
                                if ui.button(self.t("Quitar comando", "Clear command")).clicked() {
                                    self.composer = format!("{target} ");
                                    self.focus_composer_end(ui.ctx(), Id::new("composer-input"));
                                }
                            });
                            ui.add_space(6.0);
                        } else if crate::actions::rea_target_only(&self.composer) {
                            let suggestions = [
                                (self.t("Resumen", "Overview"), self.t("Resume qué contiene este archivo y distingue los hechos de las hipótesis.", "Summarize this file and distinguish facts from hypotheses.")),
                                (self.t("Inicio", "Startup"), self.t("Explica por dónde empieza la aplicación y qué archivo o función conviene revisar después.", "Explain where the application starts and which file or function to inspect next.")),
                                (self.t("Datos", "Data"), self.t("¿Qué evidencia hay de cómo se guardan y recuperan los datos? Indica qué falta comprobar.", "What evidence shows how data is saved and retrieved? Identify what remains unverified.")),
                            ];
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space(10.0);
                                if ui.button(self.t("Cambiar archivo", "Change file")).clicked() {
                                    self.choose_rea_file();
                                }
                                for &command in crate::actions::rea_shortcuts(&self.composer) {
                                    let (label, hint) = match command {
                                        "/method *" => (self.t("Métodos", "Methods"), self.t("Listar métodos DEX. Sustituye * por un nombre para filtrar.", "List DEX methods. Replace * with a name to filter.")),
                                        "/dependencies" => (self.t("Dependencias", "Dependencies"), self.t("Ver bibliotecas declaradas por arquitectura", "Show declared libraries by architecture")),
                                        "/overlays" => ("Overlays", self.t("Requiere el archivo .apk.overlays junto al APK.", "Requires the .apk.overlays file next to the APK.")),
                                        _ => continue,
                                    };
                                    if ui.button(label).on_hover_text(hint).clicked() {
                                        self.composer = format!("{} {command}", self.composer.trim_end());
                                        self.focus_composer_tail(ui.ctx(), Id::new("composer-input"), usize::from(command == "/method *"));
                                    }
                                }
                                for (label, prompt) in suggestions {
                                    if ui.button(label).on_hover_text(prompt).clicked() {
                                        self.composer = format!("{} {prompt}", self.composer.trim_end());
                                        self.focus_composer_end(ui.ctx(), Id::new("composer-input"));
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        }
                        // Controls row: attach, access picker, send.
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            let plus = widgets::icon_button(ui, &p, ph::PLUS, 32.0, self.t("Agregar", "Add"));
                            egui::Popup::menu(&plus).show(|ui| {
                                ui.set_min_width(210.0);
                                if ui.button(format!("{}  {}", ph::FOLDER_PLUS, self.t("Agregar carpeta de proyecto", "Add project folder"))).clicked() {
                                    self.add_project();
                                }
                                if ui.button(format!("{}  {}", ph::FILE_PLUS, self.t("Mencionar un archivo", "Mention a file"))).clicked()
                                    && let Some(root) = self.selected_project().map(|p| p.root.clone())
                                    && let Some(file) = rfd::FileDialog::new().set_directory(&root).pick_file()
                                    && let Ok(relative) = file.strip_prefix(&root)
                                {
                                    let path = relative.to_string_lossy().replace('\\', "/");
                                    if !self.composer.is_empty() && !self.composer.ends_with(' ') {
                                        self.composer.push(' ');
                                    }
                                    if path.chars().any(char::is_whitespace) {
                                        self.composer.push_str(&format!("\"/workspace/{path}\" "));
                                    } else {
                                        self.composer.push_str(&format!("/workspace/{path} "));
                                    }
                                }
                            });
                            if widgets::footer_chip_with_active_fill(ui, &p, ph::LIST_CHECKS, self.t("Plan", "Plan"), self.plan_mode, Palette::mix(p.ink, p.hover, 0.12))
                                .on_hover_text(self.t("Planificar antes de ejecutar", "Plan before executing"))
                                .clicked()
                            {
                                self.plan_mode = !self.plan_mode;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(12.0);
                                let can_send = !self.composer.trim().is_empty();
                                if widgets::send_button(ui, &p, can_send).on_hover_text(self.t("Enviar (copia el prompt)", "Send (copies the prompt)")).clicked() {
                                    self.send(ui.ctx());
                                }
                                ui.add_space(8.0);
                                self.access_picker(ui);
                            });
                        });
                        ui.add_space(8.0);
                        // Footer: project, files, skills, terminal.
                        let line_y = ui.cursor().top();
                        ui.painter().hline(ui.max_rect().x_range(), line_y, Stroke::new(1.0_f32, p.line));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let project_name = self.selected_project().map(|p| p.name.clone());
                            let chip = widgets::footer_chip(ui, &p, ph::FOLDER_SIMPLE, project_name.as_deref().unwrap_or(self.t("Elegir proyecto", "Choose project")), false);
                            egui::Popup::menu(&chip).show(|ui| {
                                ui.set_min_width(220.0);
                                let projects: Vec<(String, String)> = self.ws.projects.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                                for (id, name) in projects {
                                    let selected = self.ws.selected_project.as_deref() == Some(id.as_str());
                                    if ui.selectable_label(selected, format!("{}  {name}", ph::FOLDER_SIMPLE)).clicked() {
                                        self.ws.selected_project = Some(id);
                                        self.ws.selected_chat = None;
                                        self.dirty = true;
                                    }
                                }
                                ui.separator();
                                if ui.button(format!("{}  {}", ph::FOLDER_PLUS, self.t("Agregar carpeta…", "Add folder…"))).clicked() {
                                    self.add_project();
                                }
                            });
                            if widgets::footer_chip(ui, &p, ph::FILES, self.t("Archivos", "Files"), self.files_open).clicked() {
                                self.files_open = !self.files_open;
                            }
                            let tools = widgets::footer_chip(ui, &p, ph::WRENCH, self.t("Herramientas", "Tools"), false);
                            egui::Popup::menu(&tools).show(|ui| {
                                ui.set_min_width(230.0);
                                if ui.button(self.t("REA (Beta) · Elegir archivo", "REA (Beta) · Choose file")).clicked() {
                                    self.choose_rea_file();
                                }
                                ui.label(RichText::new(self.t("Inspecciona y continúa en el chat", "Inspect and continue in chat")).color(p.faint));
                            });
                            let skills = widgets::footer_chip(ui, &p, ph::AT, self.t("Habilidades", "Skills"), false);
                            if skills.clicked() {
                                self.refresh_skills(true);
                                self.skill_filter.clear();
                            }
                            egui::Popup::menu(&skills)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| self.skill_menu(ui));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(12.0);
                                if widgets::icon_button_colored(ui, &p, ph::LAPTOP, 28.0, self.t("Terminal", "Terminal"), p.soft, self.terminal_open).clicked() {
                                    self.terminal_open = !self.terminal_open;
                                }
                            });
                        });
                        ui.add_space(4.0);
                    });
            });
        });
        ui.add_space(18.0);
    }

    /// The access picker that replaces the old model picker: Full access, approval, read only.
    fn access_picker(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let (icon, label) = match self.ws.settings.access {
            Access::Full => (ph::SHIELD_WARNING, self.t("Acceso completo", "Full access")),
            Access::Approval => (ph::SHIELD_CHECK, self.t("Ejecutar con aprobación", "Run with approval")),
            Access::ReadOnly => (ph::EYE, self.t("Solo lectura", "Read only")),
        };
        let button = widgets::pill(ui, &p, Some(icon), label, true, true, access_tint(&p, self.ws.settings.access));
        let options = [
            (Access::Full, ph::SHIELD_WARNING, self.t("Acceso completo", "Full access"), self.t("Edita archivos y ejecuta comandos sin preguntar.", "Edits files and runs commands without asking.")),
            (Access::Approval, ph::SHIELD_CHECK, self.t("Ejecutar con aprobación", "Run with approval"), self.t("Cada edición y comando espera tu aprobación.", "Every edit and command waits for your approval.")),
            (Access::ReadOnly, ph::EYE, self.t("Solo lectura", "Read only"), self.t("Solo lee y busca. No edita ni ejecuta.", "Only reads and searches. No edits or commands.")),
        ];
        let mut chosen = None;
        egui::Popup::menu(&button)
            .align(egui::RectAlign::TOP_END)
            .show(|ui| {
                ui.set_width(296.0);
                ui.label(RichText::new(self.t("Acceso", "Access")).font(theme::semibold(px(11.0))).color(p.faint));
                ui.add_space(4.0);
                for (access, icon, title, detail) in options {
                    let on = self.ws.settings.access == access;
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(296.0, 55.0), Sense::click());
                    if on || response.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), if on { p.accent_wash } else { p.hover });
                    }
                    if on {
                        ui.painter().rect_stroke(rect, CornerRadius::same(theme::R_SM), Stroke::new(1.0_f32, p.accent_edge), StrokeKind::Inside);
                    }
                    let tint = access_tint(&p, access).map_or(p.ink, |t| t.0);
                    ui.painter().text(egui::pos2(rect.left() + 17.0, rect.top() + 18.0), Align2::CENTER_CENTER, icon, theme::icon(17.0), tint);
                    ui.painter().text(egui::pos2(rect.left() + 35.0, rect.top() + 18.0), Align2::LEFT_CENTER, title, theme::semibold(px(12.0)), p.ink);
                    ui.painter().text(egui::pos2(rect.left() + 35.0, rect.top() + 37.0), Align2::LEFT_CENTER, detail, theme::ui(px(10.5)), p.soft);
                    if on {
                        ui.painter().text(egui::pos2(rect.right() - 14.0, rect.top() + 18.0), Align2::CENTER_CENTER, ph::CHECK, theme::icon(14.0), p.ink);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        chosen = Some(access);
                    }
                }
            });
        if let Some(access) = chosen {
            self.ws.settings.access = access;
            self.dirty = true;
        }
    }
}

/// Full access in a soft orange and approval in yellow, for the dark and light
/// themes: (text and icon, fill, border). Read only keeps the plain look.
fn access_tint(p: &theme::Palette, access: Access) -> Option<(Color32, Color32, Color32)> {
    let rgb = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    match (access, p.dark) {
        (Access::Full, true) => Some((rgb(0xf5a86b), rgb(0x35241a), rgb(0x6a4529))),
        (Access::Full, false) => Some((rgb(0xb45309), rgb(0xfff1e6), rgb(0xf1c9a5))),
        (Access::Approval, true) => Some((rgb(0xeccb6a), rgb(0x332c15), rgb(0x66561f))),
        (Access::Approval, false) => Some((rgb(0x8a6a00), rgb(0xfff8d6), rgb(0xe9d58a))),
        (Access::ReadOnly, _) => None,
    }
}

// ---------- skill menu ----------

impl App {
    /// Skills that match the `/` word being typed at the end of the composer, best first.
    fn slash_matches(&self) -> Vec<(String, String)> {
        if self.slash_dismissed.as_deref() == Some(self.composer.as_str()) {
            return Vec::new();
        }
        if crate::skills::rea_query(&self.composer).is_some() {
            return vec![("@rea".into(), self.t("Elegir archivo del proyecto", "Choose project file").into())];
        }
        let Some((_, query)) = crate::skills::slash_query(&self.composer) else { return Vec::new() };
        let needle = query.to_lowercase();
        let mut found: Vec<(String, String)> = self
            .all_skills()
            .into_iter()
            .filter(|(name, description, _)| needle.is_empty() || name.to_lowercase().contains(&needle) || description.to_lowercase().contains(&needle))
            .map(|(name, description, _)| (name, description))
            .collect();
        found.sort_by_key(|(name, _)| !name.to_lowercase().starts_with(&needle));
        found.truncate(40);
        found
    }

    /// The `/` menu that floats above the composer, like the Skills chip menu.
    fn slash_menu(&mut self, ui: &mut Ui, anchor: egui::Rect, matches: &[(String, String)], selected: usize) -> Option<String> {
        let p = self.palette;
        let width = anchor.width().clamp(260.0, 420.0);
        let mut picked = None;
        let area = egui::Area::new(Id::new("slash-menu"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(anchor.left_top() + egui::vec2(-6.0, -14.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(p.popover)
                    .stroke(Stroke::new(1.0_f32, p.edge))
                    .corner_radius(CornerRadius::same(theme::R_LG))
                    .inner_margin(egui::Margin::same(6))
                    .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(70) })
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.label(RichText::new(if matches.first().is_some_and(|(name, _)| name.starts_with('@')) { self.t("Investigar", "Investigate") } else { self.t("Habilidades", "Skills") }).font(theme::semibold(px(10.5))).color(p.faint));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(6.0);
                                ui.label(RichText::new(self.t("↑↓ elegir · Enter usar · Esc cerrar", "↑↓ choose · Enter use · Esc close")).font(theme::ui(px(9.5))).color(p.faint));
                            });
                        });
                        ui.add_space(2.0);
                        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                            for (index, (name, description)) in matches.iter().enumerate() {
                                let height = if description.is_empty() { 30.0 } else { 44.0 };
                                let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
                                let on = index == selected;
                                if on || response.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), p.hover);
                                }
                                if on {
                                    response.scroll_to_me(None);
                                }
                                let top = if description.is_empty() { rect.center().y } else { rect.top() + 14.0 };
                                ui.painter().text(egui::pos2(rect.left() + 10.0, top), Align2::LEFT_CENTER, if name.starts_with('@') { name.clone() } else { format!("/{name}") }, theme::semibold(px(11.5)), p.ink);
                                if !description.is_empty() {
                                    let clip = rect.shrink2(egui::vec2(10.0, 0.0));
                                    ui.painter().with_clip_rect(clip).text(egui::pos2(rect.left() + 10.0, rect.top() + 32.0), Align2::LEFT_CENTER, truncate(description, 80), theme::ui(px(10.0)), p.faint);
                                }
                                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    picked = Some(name.clone());
                                }
                            }
                        });
                    });
            });
        let rect = area.response.rect;
        ui.data_mut(|d| d.insert_temp(Id::new("slash-menu-rect"), rect));
        picked
    }

    /// Replace the `/` word being typed with the chosen skill and keep typing after it.
    fn insert_skill(&mut self, ctx: &egui::Context, input: Id, name: &str) {
        let start = if name == "@rea" { crate::skills::rea_query(&self.composer) } else { crate::skills::slash_query(&self.composer) }.map_or(self.composer.len(), |(start, _)| start);
        self.composer.truncate(start);
        if !name.starts_with('@') { self.composer.push('/'); }
        self.composer.push_str(name);
        self.composer.push(' ');
        if name == "@rea" { self.choose_rea_file(); }
        self.slash_index = 0;
        ctx.data_mut(|d| d.remove::<egui::Rect>(Id::new("slash-menu-rect")));
        self.focus_composer_end(ctx, input);
    }

    fn focus_composer_end(&self, ctx: &egui::Context, input: Id) {
        self.focus_composer_tail(ctx, input, 0);
    }

    fn focus_composer_tail(&self, ctx: &egui::Context, input: Id, selection_len: usize) {
        ctx.memory_mut(|m| m.request_focus(input));
        if let Some(mut state) = TextEdit::load_state(ctx, input) {
            let len = self.composer.chars().count();
            let end = egui::text::CCursor::new(len);
            let start = egui::text::CCursor::new(len.saturating_sub(selection_len));
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(start, end)));
            state.store(ctx, input);
        }
    }

    fn skill_menu(&mut self, ui: &mut Ui) {
        let p = self.palette;
        ui.set_width(340.0);
        let hint = self.t("Buscar habilidades…", "Search skills…");
        ui.add(TextEdit::singleline(&mut self.skill_filter).hint_text(hint).desired_width(f32::INFINITY).margin(egui::vec2(8.0, 5.0)));
        ui.add_space(4.0);
        let needle = self.skill_filter.trim().to_lowercase();
        let all = self.all_skills();
        let shown: Vec<_> = all
            .iter()
            .filter(|(name, description, _)| needle.is_empty() || name.to_lowercase().contains(&needle) || description.to_lowercase().contains(&needle))
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new(self.t("No se encontraron habilidades.", "No skills found.")).font(theme::ui(px(11.0))).color(p.faint));
            return;
        }
        let mut picked = None;
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (name, description, _) in shown {
                let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), if description.is_empty() { 28.0 } else { 44.0 }), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(theme::R_SM), p.hover);
                }
                let top = if description.is_empty() { rect.center().y } else { rect.top() + 14.0 };
                ui.painter().text(egui::pos2(rect.left() + 8.0, top), Align2::LEFT_CENTER, if name.starts_with('@') { name.clone() } else { format!("/{name}") }, theme::semibold(px(11.5)), p.ink);
                if !description.is_empty() {
                    let clip = rect.shrink2(egui::vec2(8.0, 0.0));
                    ui.painter().with_clip_rect(clip).text(egui::pos2(rect.left() + 8.0, rect.top() + 32.0), Align2::LEFT_CENTER, truncate(description, 70), theme::ui(px(10.0)), p.faint);
                }
                if response.on_hover_text(description.as_str()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    picked = Some(name.clone());
                }
            }
        });
        if let Some(name) = picked {
            self.composer = format!("/{name} {}", self.composer.trim_start());
            ui.close();
        }
    }
}

// ---------- files, terminal, settings ----------

impl App {
    fn files_panel(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        egui::SidePanel::right("files")
            .default_width(theme::RIGHT_PANEL_WIDTH)
            .min_width(240.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(p.sunk).inner_margin(egui::Margin::same(12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("Archivos", "Files")).font(theme::semibold(px(12.0))).color(p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, &p, ph::X, 26.0, self.t("Cerrar", "Close")).clicked() {
                            self.files_open = false;
                        }
                    });
                });
                ui.add_space(6.0);
                let Some(root) = self.selected_project().map(|p| p.root.clone()) else {
                    ui.label(RichText::new(self.t("Elige un proyecto para ver sus archivos.", "Choose a project to see its files.")).color(p.faint));
                    return;
                };
                let preview_height = if self.file_preview.is_some() { ui.available_height() * 0.45 } else { 0.0 };
                egui::ScrollArea::vertical()
                    .id_salt("file-tree")
                    .max_height(ui.available_height() - preview_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(file) = file_tree(ui, &p, &root, 0) {
                            let text = std::fs::read(&file)
                                .map(|bytes| {
                                    if bytes.contains(&0) {
                                        "[binary file]".to_owned()
                                    } else {
                                        let mut text = String::from_utf8_lossy(&bytes).into_owned();
                                        if text.len() > 200_000 {
                                            text.truncate(text.floor_char_boundary(200_000));
                                        }
                                        text
                                    }
                                })
                                .unwrap_or_else(|e| e.to_string());
                            let name = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
                            self.file_preview = Some((name, text));
                        }
                    });
                if let Some((name, text)) = self.file_preview.clone() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&name).font(theme::mono(px(11.0))).color(p.soft));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::icon_button(ui, &p, ph::X, 24.0, self.t("Cerrar vista previa", "Close preview")).clicked() {
                                self.file_preview = None;
                            }
                            if widgets::icon_button(ui, &p, ph::AT, 24.0, self.t("Mencionar en el mensaje", "Mention in the message")).clicked() {
                                self.composer.push_str(&format!(" /workspace/{name} "));
                            }
                        });
                    });
                    egui::ScrollArea::both().id_salt("file-preview").auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(text).font(theme::mono(px(11.0))).color(p.soft)).extend());
                    });
                }
            });
    }

    fn terminal_panel(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let root = self.selected_project().map(|p| p.root.clone());
        let es = self.spanish();
        egui::TopBottomPanel::bottom("terminal")
            .default_height(240.0)
            .min_height(120.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(p.sunk).inner_margin(egui::Margin::same(12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::TERMINAL_WINDOW).font(theme::icon(15.0)).color(p.soft));
                    ui.label(RichText::new(self.t("Terminal", "Terminal")).font(theme::semibold(px(12.0))).color(p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, &p, ph::X, 26.0, self.t("Cerrar", "Close")).clicked() {
                            self.terminal_open = false;
                        }
                    });
                });
                ui.scope(|ui| {
                    ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, theme::mono(px(11.5)));
                    self.terminal.show(ui, root.as_deref(), es);
                });
            });
    }

    fn settings_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let column = (ui.available_width() - 64.0).clamp(120.0, 720.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(28.0);
            let side = ((ui.available_width() - column) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(column);
                    ui.label(RichText::new(self.t("Ajustes", "Settings")).font(theme::semibold(px(19.0))).color(p.ink));
                    ui.add_space(18.0);

                    section(ui, &p, self.t("Versión", "Version"), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(concat!("Programming with anything ", env!("CARGO_PKG_VERSION")));
                            if widgets::text_button(ui, &p, self.t("Ver actualizaciones", "View updates"), false, None).clicked() {
                                open_url(RELEASES_URL);
                            }
                        });
                        if !self.update_message.is_empty() { ui.label(&self.update_message); }
                    });

                    section(ui, &p, self.t("Apariencia", "Appearance"), |ui| {
                        ui.horizontal(|ui| {
                            for (theme_choice, label) in [(Theme::Dark, self.t("Oscuro", "Dark")), (Theme::Light, self.t("Claro", "Light"))] {
                                let on = self.ws.settings.theme == theme_choice || (theme_choice == Theme::Dark && self.ws.settings.theme == Theme::System);
                                if widgets::text_button(ui, &p, label, on, None).clicked() {
                                    self.ws.settings.theme = theme_choice;
                                    self.palette = if theme_choice == Theme::Light { theme::LIGHT } else { theme::DARK };
                                    theme::apply(ui.ctx(), &self.palette);
                                    self.dirty = true;
                                }
                            }
                        });
                    });

                    section(ui, &p, self.t("Idioma de las respuestas", "Reply language"), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (code, label) in [("", "Auto"), ("es", "Español"), ("en", "English"), ("pt-br", "Português"), ("fr", "Français"), ("de", "Deutsch")] {
                                let on = self.ws.settings.language == code;
                                if widgets::text_button(ui, &p, label, on, None).clicked() {
                                    self.ws.settings.language = code.to_owned();
                                    self.dirty = true;
                                }
                            }
                        });
                    });

                    section(ui, &p, self.t("Instrucciones generales", "Standing instructions"), |ui| {
                        ui.label(RichText::new(self.t("Se agregan a cada prompt, junto al árbol del proyecto y AGENTS.md.", "Added to every prompt, with the project tree and AGENTS.md.")).font(theme::ui(px(11.0))).color(p.faint));
                        ui.add_space(4.0);
                        if ui.add(TextEdit::multiline(&mut self.ws.settings.instructions).desired_rows(5).desired_width(f32::INFINITY)).changed() {
                            self.dirty = true;
                        }
                    });

                    let found = self.library.clone();
                    let spanish = self.spanish();
                    section(ui, &p, self.t("Habilidades", "Skills"), |ui| {
                        ui.label(RichText::new(self.t("Escribe /nombre al inicio del mensaje para incluir una habilidad.", "Start a message with /name to include a skill.")).font(theme::ui(px(11.0))).color(p.faint));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let count = if spanish { format!("{} encontradas en este PC y en el proyecto", found.len()) } else { format!("{} found on this PC and in the project", found.len()) };
                            ui.label(RichText::new(count).font(theme::semibold(px(11.5))).color(p.soft));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::icon_button(ui, &p, ph::ARROWS_CLOCKWISE, 24.0, if spanish { "Volver a buscar" } else { "Rescan" }).clicked() {
                                    self.library_for = None;
                                }
                            });
                        });
                        egui::ScrollArea::vertical().id_salt("found-skills").max_height(260.0).show(ui, |ui| {
                            for skill in &found {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("/{}", skill.name)).font(theme::mono(px(11.5))).color(p.ink));
                                    ui.label(RichText::new(skill.source).font(theme::ui(px(10.0))).color(p.faint));
                                }).response.on_hover_text(skill.path.display().to_string());
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new(self.t("Importadas", "Imported")).font(theme::semibold(px(11.5))).color(p.soft));
                        let mut remove = None;
                        for (index, skill) in self.ws.skills.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("/{}", skill.name)).font(theme::mono(px(11.5))).color(p.ink));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button(ui, &p, ph::TRASH, 24.0, self.t("Quitar", "Remove")).clicked() {
                                        remove = Some(index);
                                    }
                                });
                            });
                        }
                        if let Some(index) = remove {
                            self.ws.skills.remove(index);
                            self.dirty = true;
                        }
                        if widgets::text_button(ui, &p, self.t("Importar SKILL.md…", "Import SKILL.md…"), false, Some(ph::FILE_PLUS)).clicked()
                            && let Some(file) = rfd::FileDialog::new().add_filter("Markdown", &["md"]).pick_file()
                            && let Ok(content) = std::fs::read_to_string(&file)
                        {
                            let name = file
                                .parent()
                                .filter(|_| file.file_name().is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md")))
                                .and_then(|dir| dir.file_name())
                                .or_else(|| file.file_stem())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "skill".into());
                            self.ws.skills.push(crate::history::Skill { name, content });
                            self.dirty = true;
                        }
                    });

                    section(ui, &p, self.t("Historial anterior", "Previous history"), |ui| {
                        ui.label(RichText::new(self.t("Importa proyectos y chats de la versión anterior (Electron).", "Import projects and chats from the previous (Electron) version.")).font(theme::ui(px(11.0))).color(p.faint));
                        ui.add_space(4.0);
                        let legacy = Store::legacy_dir();
                        let enabled = legacy.is_some() && self.store.is_some();
                        if ui.add_enabled_ui(enabled, |ui| widgets::text_button(ui, &p, self.t("Importar historial", "Import history"), false, Some(ph::DOWNLOAD_SIMPLE))).inner.clicked()
                            && let (Some(store), Some(dir)) = (self.store.clone(), legacy)
                        {
                            match store.import_legacy(&mut self.ws, &dir) {
                                Ok(report) => {
                                    let text = format!("{} {} · {} chats", report.projects, self.t("proyectos", "projects"), report.chats);
                                    self.notify(text);
                                    self.dirty = true;
                                }
                                Err(error) => self.error = Some(error.to_string()),
                            }
                        }
                    });

                    section(ui, &p, self.t("Licencia", "License"), |ui| {
                        ui.label(RichText::new("Apache License 2.0 · Copyright 2026 Programming with anything contributors").font(theme::ui(px(11.0))).color(p.soft));
                    });
                });
            });
        });
    }

    fn toast_layer(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        if let Some(error) = self.error.clone() {
            egui::Area::new(Id::new("error")).anchor(Align2::CENTER_TOP, egui::vec2(0.0, 48.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                egui::Frame::new().fill(p.red_wash).stroke(Stroke::new(1.0_f32, p.red_line)).corner_radius(CornerRadius::same(theme::R_MD)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(error).color(p.red));
                        if widgets::icon_button(ui, &p, ph::X, 22.0, "").clicked() {
                            self.error = None;
                        }
                    });
                });
            });
        }
        let Some((text, at)) = self.toast.clone() else { return };
        if at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        egui::Area::new(Id::new("toast")).anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -28.0)).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
            egui::Frame::new().fill(p.popover).stroke(Stroke::new(1.0_f32, p.edge)).corner_radius(CornerRadius::same(theme::R_MD)).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.label(RichText::new(text).font(theme::ui(px(12.0))).color(p.ink));
            });
        });
    }
}

// ---------- helpers ----------

fn section(ui: &mut Ui, p: &Palette, title: &str, body: impl FnOnce(&mut Ui)) {
    widgets::card_frame(p, theme::R_LG).show(ui, |ui| {
        ui.set_width(ui.available_width().max(1.0));
        ui.label(RichText::new(title).font(theme::semibold(px(12.5))).color(p.ink));
        ui.add_space(6.0);
        body(ui);
    });
    ui.add_space(12.0);
}

fn toggle(set: &mut HashSet<String>, key: &str) {
    if !set.remove(key) {
        set.insert(key.to_owned());
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn relative_time(ms: u64, es: bool) -> String {
    let now = timestamp();
    let minutes = now.saturating_sub(ms) / 60_000;
    match (minutes, es) {
        (0, true) => "ahora".into(),
        (0, false) => "now".into(),
        (m, _) if m < 60 => format!("{m} min"),
        (m, _) if m < 60 * 24 => format!("{} h", m / 60),
        (m, true) => format!("{} d", m / (60 * 24)),
        (m, false) => format!("{}d", m / (60 * 24)),
    }
}

/// Colored unified-diff style view of a patch or a command.
fn patch_view(ui: &mut Ui, p: &Palette, text: &str) {
    for line in text.lines().take(400) {
        let color = if line.starts_with("***") || line.starts_with("@@") {
            p.faint
        } else if line.starts_with('+') {
            p.green
        } else if line.starts_with('-') {
            p.red
        } else {
            p.soft
        };
        ui.label(RichText::new(line).font(theme::mono(px(10.5))).color(color));
    }
}

/// A lazily expanded folder tree. Returns a file the person clicked.
fn file_tree(ui: &mut Ui, p: &Palette, dir: &Path, depth: usize) -> Option<PathBuf> {
    const SKIP: &[&str] = &[".git", "node_modules", "target", "dist", "build", ".next", ".venv", "__pycache__", "out"];
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().to_lowercase()));
    let mut clicked = None;
    for entry in entries.into_iter().take(400) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if SKIP.contains(&name.as_str()) {
                continue;
            }
            let id = Id::new(("dir", path.to_string_lossy().to_string()));
            egui::CollapsingHeader::new(RichText::new(format!("{}  {name}", ph::FOLDER_SIMPLE)).font(theme::ui(px(11.5))).color(p.soft))
                .id_salt(id)
                .default_open(false)
                .show(ui, |ui| {
                    if depth < 12
                        && let Some(file) = file_tree(ui, p, &path, depth + 1)
                    {
                        clicked = Some(file);
                    }
                });
        } else {
            let response = ui.add(
                egui::Label::new(RichText::new(format!("{}  {name}", ph::FILE)).font(theme::ui(px(11.5))).color(p.soft))
                    .sense(Sense::click())
                    .selectable(false),
            );
            if response.clicked() {
                clicked = Some(path);
            }
        }
    }
    clicked
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

fn open_path(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        open_url(&path.to_string_lossy());
    }
}

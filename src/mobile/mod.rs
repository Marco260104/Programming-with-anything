//! Mobile access: a temporary Cloudflare tunnel to a small local web app that lets
//! a phone drive the same projects and chats, protected by a one-time access key.
//!
//! Nothing runs until the person presses "Generate mobile link"; stopping it (or
//! closing the app) ends the tunnel, the server and every session.

pub mod auth;
mod e2e;
mod server;
mod tunnel;

pub use tunnel::Stage;

use eframe::egui;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the phone asked for. The window's update loop answers it.
pub enum Command {
    State,
    Skills,
    Chat { project: String, chat: String, since: u64 },
    Send { project: String, chat: Option<String>, text: String },
    Reply { project: String, chat: String, text: String },
    Decide { project: String, chat: String, index: usize, approve: bool },
    ApproveAll { project: String, chat: String },
    Cancel { project: String, chat: String },
    NewChat { project: String },
    Access(String),
}

pub struct Call {
    pub command: Command,
    pub reply: Sender<Result<Value, String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    Starting(Stage),
    Ready { url: String },
    Failed(String),
}

struct Live {
    server: server::Server,
    tunnel: Option<tunnel::Tunnel>,
}

pub struct MobileAccess {
    pub dialog: bool,
    status: Arc<Mutex<Status>>,
    live: Arc<Mutex<Option<Live>>>,
    /// Bumped on every start and stop so a slow start that was cancelled is discarded.
    generation: Arc<Mutex<u64>>,
    key: Option<String>,
    qr: Option<(String, qrcodegen::QrCode)>,
    calls: Receiver<Call>,
    sender: Sender<Call>,
    last_check: Instant,
}

impl Default for MobileAccess {
    fn default() -> Self {
        let (sender, calls) = mpsc::channel();
        Self {
            dialog: false,
            status: Arc::new(Mutex::new(Status::Off)),
            live: Arc::new(Mutex::new(None)),
            generation: Arc::new(Mutex::new(0)),
            key: None,
            qr: None,
            calls,
            sender,
            last_check: Instant::now(),
        }
    }
}

fn tools_dir() -> Option<PathBuf> {
    Some(crate::history::data_dir()?.join("Programming-with-anything").join("tools"))
}

impl MobileAccess {
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn active(&self) -> bool {
        matches!(self.status(), Status::Ready { .. })
    }

    pub fn busy(&self) -> bool {
        matches!(self.status(), Status::Starting(_))
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Open sessions (phones signed in right now).
    pub fn sessions(&self) -> usize {
        self.live
            .lock()
            .unwrap()
            .as_ref()
            .map_or(0, |live| live.server.shared.auth.lock().unwrap().session_count())
    }

    pub fn locked(&self) -> bool {
        self.live
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|live| live.server.shared.auth.lock().unwrap().locked())
    }

    /// Start the server, make sure cloudflared is installed and open the tunnel,
    /// on a worker thread. Progress shows in [`Self::status`].
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.busy() || self.active() {
            return;
        }
        self.stop();
        let generation = {
            let mut g = self.generation.lock().unwrap();
            *g += 1;
            *g
        };
        let key = auth::new_key();
        self.key = Some(key.clone());
        *self.status.lock().unwrap() = Status::Starting(Stage::Checking);
        let (status, live, current, sender, ctx) =
            (self.status.clone(), self.live.clone(), self.generation.clone(), self.sender.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("mobile-start".into()).spawn(move || {
            let still_wanted = || *current.lock().unwrap() == generation;
            let progress = |stage: Stage| {
                if still_wanted() {
                    *status.lock().unwrap() = Status::Starting(stage);
                    ctx.request_repaint();
                }
            };
            let result = (|| -> Result<Live, String> {
                let dir = tools_dir().ok_or("No user data folder for cloudflared.")?;
                let program = tunnel::ensure(&dir, &progress)?;
                progress(Stage::Starting);
                let server = server::Server::start(&key, sender, ctx.clone()).map_err(|e| format!("Local server: {e}"))?;
                progress(Stage::Connecting);
                let mut tunnel = tunnel::Tunnel::open(&program, server.port)?;
                server.set_public_url(&tunnel.url);
                // Show the link only once it opens from the internet.
                progress(Stage::Publishing);
                tunnel.wait_until_public(&still_wanted);
                if !tunnel.running() {
                    return Err("Cloudflare closed the tunnel. Try again.".into());
                }
                Ok(Live { server, tunnel: Some(tunnel) })
            })();
            if !still_wanted() {
                return; // Stopped meanwhile: dropping `result` closes everything.
            }
            match result {
                Ok(started) => {
                    let url = started.tunnel.as_ref().map(|t| t.url.clone()).unwrap_or_default();
                    *live.lock().unwrap() = Some(started);
                    *status.lock().unwrap() = Status::Ready { url };
                }
                Err(error) => *status.lock().unwrap() = Status::Failed(error),
            }
            ctx.request_repaint();
        });
    }

    /// End the tunnel, the server and every session.
    pub fn stop(&mut self) {
        *self.generation.lock().unwrap() += 1;
        let live = self.live.lock().unwrap().take();
        drop(live);
        self.key = None;
        self.qr = None;
        *self.status.lock().unwrap() = Status::Off;
    }

    /// A new key; every phone has to sign in again.
    pub fn regenerate_key(&mut self) {
        let guard = self.live.lock().unwrap();
        if let Some(live) = guard.as_ref() {
            let key = auth::new_key();
            *live.server.shared.auth.lock().unwrap() = auth::Auth::new(&key);
            drop(guard);
            self.key = Some(key);
        }
    }

    /// The QR code for the link, cached per URL.
    pub fn qr(&mut self, url: &str) -> Option<&qrcodegen::QrCode> {
        if self.qr.as_ref().is_none_or(|(u, _)| u != url) {
            let code = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium).ok()?;
            self.qr = Some((url.to_owned(), code));
        }
        self.qr.as_ref().map(|(_, code)| code)
    }

    /// Requests waiting for the window, and a check that the tunnel is still up.
    pub fn take_calls(&mut self) -> Vec<Call> {
        if self.last_check.elapsed() > Duration::from_secs(3) {
            self.last_check = Instant::now();
            let mut guard = self.live.lock().unwrap();
            let died = guard
                .as_mut()
                .and_then(|live| live.tunnel.as_mut())
                .is_some_and(|tunnel| !tunnel.running());
            if died {
                *guard = None;
                drop(guard);
                self.key = None;
                *self.status.lock().unwrap() = Status::Failed("The Cloudflare tunnel closed. Generate a new link.".into());
            }
        }
        self.calls.try_iter().collect()
    }
}

impl Drop for MobileAccess {
    fn drop(&mut self) {
        self.stop();
    }
}

//! A small HTTP/1.1 server on 127.0.0.1 that serves the mobile site and its JSON API.
//! Only `cloudflared` (and this computer) can reach it; every API call except the
//! login challenge needs a session cookie, and app changes are handed to the
//! window's own update loop through [`super::Call`].

use super::auth::{Auth, LoginError};
use super::e2e;
use super::{Answer, Call, Command};
use eframe::egui;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const MAX_HEADER: usize = 16 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
const COOKIE: &str = "pwa_session";

const INDEX: &str = include_str!("web/index.html");
const SCRIPT: &str = include_str!("web/app.js");
const STYLE: &str = include_str!("web/app.css");
const LOGO: &[u8] = include_bytes!("../../assets/mark-dark.png");
const ICON: &[u8] = include_bytes!("web/icon-192.png");
const WORDMARK: &[u8] = include_bytes!("../../assets/wordmark-dark.png");
const LOGO_LIGHT: &[u8] = include_bytes!("../../assets/mark-light.png");
const WORDMARK_LIGHT: &[u8] = include_bytes!("../../assets/wordmark-light.png");
const INTRO: &str = include_str!("../../brand/intro.svg");

/// The page with the launch animation (brand/intro.svg) inlined, so the site's
/// stylesheet can animate each glyph exactly like the desktop splash.
fn index() -> &'static str {
    static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PAGE.get_or_init(|| {
        let svg: String = INTRO
            .lines()
            .filter(|line| !line.trim_start().starts_with("<!--"))
            .collect::<Vec<_>>()
            .join("\n")
            .replacen("<svg ", "<svg id=\"intro\" role=\"img\" aria-label=\"Programming with anything\" ", 1);
        INDEX.replacen("<!--intro-->", &svg, 1)
    })
}

/// The page in the desktop app's language, so the phone always matches the computer.
fn page(spanish: bool) -> std::borrow::Cow<'static, str> {
    if spanish {
        index().into()
    } else {
        index().replacen("<html lang=\"es\">", "<html lang=\"en\">", 1).into()
    }
}

const SECURITY_HEADERS: &str = "X-Content-Type-Options: nosniff\r\n\
X-Frame-Options: DENY\r\n\
Referrer-Policy: no-referrer\r\n\
Cross-Origin-Opener-Policy: same-origin\r\n\
Cross-Origin-Resource-Policy: same-origin\r\n\
Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=()\r\n\
Strict-Transport-Security: max-age=31536000\r\n\
Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

pub struct Shared {
    pub auth: Mutex<Auth>,
    /// The tunnel's host name once Cloudflare assigns it.
    pub public_host: Mutex<Option<String>>,
    port: u16,
    bridge: mpsc::Sender<Call>,
    ctx: egui::Context,
    connections: AtomicUsize,
    /// Whether the desktop app is in Spanish; read each time the page is served.
    spanish: Arc<AtomicBool>,
}

pub struct Server {
    pub port: u16,
    pub shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(key: &str, bridge: mpsc::Sender<Call>, ctx: egui::Context, spanish: Arc<AtomicBool>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            auth: Mutex::new(Auth::new(key)),
            public_host: Mutex::new(None),
            port,
            bridge,
            ctx,
            connections: AtomicUsize::new(0),
            spanish,
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (thread_shared, thread_stop) = (shared.clone(), stop.clone());
        std::thread::Builder::new()
            .name("mobile-server".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                for stream in listener.incoming() {
                    if thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let shared = thread_shared.clone();
                    if shared.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                        shared.connections.fetch_sub(1, Ordering::SeqCst);
                        let _ = respond(&stream, 503, "application/json", b"{\"error\":\"busy\"}", "");
                        continue;
                    }
                    let spawned = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
                        handle(&shared, stream);
                        shared.connections.fetch_sub(1, Ordering::SeqCst);
                    });
                    if spawned.is_err() {
                        thread_shared.connections.fetch_sub(1, Ordering::SeqCst);
                    }
                }
            })?;
        Ok(Self { port, shared, stop })
    }

    pub fn set_public_url(&self, url: &str) {
        let host = url.trim_start_matches("https://").trim_end_matches('/').to_owned();
        *self.shared.public_host.lock().unwrap() = Some(host);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept so the thread sees the flag.
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), Duration::from_millis(300));
    }
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn cookie(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .filter(|(n, _)| n == "cookie")
            .flat_map(|(_, v)| v.split(';'))
            .find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
    }
}

fn read_request(stream: &TcpStream) -> Result<Request, u16> {
    let mut reader = BufReader::with_capacity(8 * 1024, stream.take((MAX_HEADER + MAX_BODY + 64 * 1024) as u64));
    let mut line = String::new();
    let mut header_bytes = 0;
    reader.read_line(&mut line).map_err(|_| 400u16)?;
    header_bytes += line.len();
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or(400u16)?.to_owned();
    let target = parts.next().ok_or(400u16)?.to_owned();
    if !parts.next().is_some_and(|v| v.starts_with("HTTP/1.")) {
        return Err(400);
    }
    let mut headers = Vec::new();
    loop {
        line.clear();
        reader.read_line(&mut line).map_err(|_| 400u16)?;
        header_bytes += line.len();
        if header_bytes > MAX_HEADER {
            return Err(431);
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        let (name, value) = trimmed.split_once(':').ok_or(400u16)?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        if headers.len() > 100 {
            return Err(431);
        }
    }
    // The API takes no query string: arguments travel inside the encrypted body.
    let path = target.split_once('?').map_or(target.as_str(), |(p, _)| p).to_owned();
    let mut request = Request { method, path, headers, body: Vec::new() };
    let chunked = request.header("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    if chunked {
        loop {
            line.clear();
            reader.read_line(&mut line).map_err(|_| 400u16)?;
            let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16).map_err(|_| 400u16)?;
            if size == 0 {
                // Trailers end with an empty line.
                loop {
                    line.clear();
                    if reader.read_line(&mut line).map_err(|_| 400u16)? == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                break;
            }
            if request.body.len() + size > MAX_BODY {
                return Err(413);
            }
            let start = request.body.len();
            request.body.resize(start + size, 0);
            reader.read_exact(&mut request.body[start..]).map_err(|_| 400u16)?;
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf).map_err(|_| 400u16)?;
        }
    } else if let Some(length) = request.header("content-length") {
        let length: usize = length.parse().map_err(|_| 400u16)?;
        if length > MAX_BODY {
            return Err(413);
        }
        request.body.resize(length, 0);
        reader.read_exact(&mut request.body).map_err(|_| 400u16)?;
    }
    Ok(request)
}

fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        421 => "Misdirected Request",
        423 => "Locked",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    }
}

fn respond(mut stream: &TcpStream, status: u16, kind: &str, body: &[u8], extra: &str) -> std::io::Result<()> {
    let cache = if kind.starts_with("application/json") || kind.starts_with("text/html") {
        "no-store"
    } else {
        "private, max-age=3600"
    };
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nConnection: close\r\n{SECURITY_HEADERS}{extra}\r\n",
        status_text(status),
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn serve(stream: &TcpStream, kind: &str, body: &[u8]) {
    let _ = respond(stream, 200, kind, body, "");
}

fn json_reply(stream: &TcpStream, status: u16, value: &Value, extra: &str) {
    let _ = respond(stream, status, "application/json; charset=utf-8", value.to_string().as_bytes(), extra);
}

fn error(stream: &TcpStream, status: u16, message: &str) {
    json_reply(stream, status, &json!({ "error": message }), "");
}

/// Accept only the tunnel's host name or this computer, so a page on another
/// site cannot reach the server through DNS rebinding.
fn host_allowed(shared: &Shared, host: &str) -> bool {
    let local = [format!("127.0.0.1:{}", shared.port), format!("localhost:{}", shared.port)];
    if local.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return true;
    }
    shared.public_host.lock().unwrap().as_deref().is_some_and(|h| h.eq_ignore_ascii_case(host))
}

fn handle(shared: &Shared, stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_nodelay(true);
    let request = match read_request(&stream) {
        Ok(request) => request,
        Err(status) => return error(&stream, status, status_text(status)),
    };
    let host = request.header("host").unwrap_or_default().to_owned();
    if !host_allowed(shared, &host) {
        return error(&stream, 421, "Unknown host");
    }
    let tunneled = !host.starts_with("127.0.0.1:") && !host.starts_with("localhost:");
    // Behind the tunnel every request comes from cloudflared, which names the real client.
    let client = if tunneled {
        request.header("cf-connecting-ip").unwrap_or("tunnel").chars().take(64).collect::<String>()
    } else {
        "local".to_owned()
    };

    if request.method == "GET" {
        match request.path.as_str() {
            "/" | "/index.html" => {
                let page = page(shared.spanish.load(Ordering::Relaxed));
                return serve(&stream, "text/html; charset=utf-8", page.as_bytes());
            }
            "/app.js" => return serve(&stream, "text/javascript; charset=utf-8", SCRIPT.as_bytes()),
            "/app.css" => return serve(&stream, "text/css; charset=utf-8", STYLE.as_bytes()),
            "/logo.png" => return serve(&stream, "image/png", LOGO),
            "/wordmark.png" => return serve(&stream, "image/png", WORDMARK),
            "/logo-light.png" => return serve(&stream, "image/png", LOGO_LIGHT),
            "/wordmark-light.png" => return serve(&stream, "image/png", WORDMARK_LIGHT),
            "/icon.png" | "/favicon.ico" => return serve(&stream, "image/png", ICON),
            "/manifest.webmanifest" => {
                let manifest = json!({
                    "name": "Programming with anything",
                    "short_name": "PwA Mobile",
                    "start_url": "/",
                    "display": "standalone",
                    "background_color": "#111112",
                    "theme_color": "#111112",
                    "icons": [{ "src": "/icon.png", "sizes": "192x192", "type": "image/png" }]
                });
                return serve(&stream, "application/manifest+json", manifest.to_string().as_bytes());
            }
            _ => {}
        }
    }
    if !request.path.starts_with("/api/") {
        return error(&stream, 404, "Not found");
    }
    if request.method == "POST" {
        // Cross-site requests are refused: the cookie is SameSite=Strict and the
        // site always sends this header and a same-origin Origin.
        if request.header("x-pwa").is_none() {
            return error(&stream, 403, "Missing request header");
        }
        if let Some(origin) = request.header("origin") {
            let expected_https = format!("https://{host}");
            let expected_http = format!("http://{host}");
            if !origin.eq_ignore_ascii_case(&expected_https) && !(!tunneled && origin.eq_ignore_ascii_case(&expected_http)) {
                return error(&stream, 403, "Cross-origin request");
            }
        }
    } else if request.method != "GET" {
        return error(&stream, 405, "Method not allowed");
    }

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/challenge") => {
            let result = shared.auth.lock().unwrap().challenge(&client);
            match result {
                Ok((salt, nonce)) => json_reply(&stream, 200, &json!({ "salt": salt, "nonce": nonce }), ""),
                Err(e) => login_error(&stream, e),
            }
            return;
        }
        ("POST", "/api/login") => {
            #[derive(Deserialize)]
            struct Login {
                nonce: String,
                proof: String,
            }
            let Ok(login) = serde_json::from_slice::<Login>(&request.body) else {
                return error(&stream, 400, "Bad login");
            };
            // A short pause on every attempt slows guessing further.
            std::thread::sleep(Duration::from_millis(250));
            let device = device_label(request.header("user-agent").unwrap_or_default());
            let result = shared.auth.lock().unwrap().login(&client, &login.nonce, &login.proof, &device);
            match result {
                Ok(token) => {
                    let secure = if tunneled { "; Secure" } else { "" };
                    let cookie = format!("Set-Cookie: {COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=43200{secure}\r\n");
                    json_reply(&stream, 200, &json!({ "ok": true }), &cookie);
                }
                Err(e) => login_error(&stream, e),
            }
            return;
        }
        _ => {}
    }

    let token = request.cookie(COOKIE).unwrap_or_default().to_owned();
    if !shared.auth.lock().unwrap().check(&token) {
        return error(&stream, 401, "Sign in again");
    }
    if request.path == "/api/logout" && request.method == "POST" {
        shared.auth.lock().unwrap().logout(&token);
        let clear = format!("Set-Cookie: {COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0\r\n");
        return json_reply(&stream, 200, &json!({ "ok": true }), &clear);
    }
    if request.path == "/api/session" {
        return json_reply(&stream, 200, &json!({ "ok": true }), "");
    }

    // Everything else is end-to-end encrypted (see `e2e`): only the phone that
    // signed in and this app hold the key, so the tunnel sees ciphertext.
    if request.method != "POST" {
        return error(&stream, 405, "Method not allowed");
    }
    let Some(key) = shared.auth.lock().unwrap().session_key(&token) else {
        return error(&stream, 401, "Sign in again");
    };
    #[derive(Deserialize)]
    struct Sealed {
        seq: u64,
        #[serde(default)]
        args: Value,
    }
    let Some(sealed) = e2e::open(&key, &e2e::request_aad(&request.path), &request.body)
        .and_then(|plain| serde_json::from_slice::<Sealed>(&plain).ok())
    else {
        return error(&stream, 400, "Could not decrypt the request");
    };
    if shared.auth.lock().unwrap().sealed_request(&token, sealed.seq).is_none() {
        return error(&stream, 409, "Repeated request");
    }
    let reply_aad = e2e::response_aad(&request.path, sealed.seq);
    let sealed_reply = |status: u16, value: &Value| json_reply(&stream, status, &e2e::seal(&key, &reply_aad, value.to_string().as_bytes()), "");
    let command = match command_for(&request.path, &sealed.args) {
        Ok(command) => command,
        Err(status) => return error(&stream, status, status_text(status)),
    };
    let (tx, rx) = mpsc::channel();
    if shared.bridge.send(Call { command, reply: tx }).is_err() {
        return error(&stream, 503, "The app is closing");
    }
    shared.ctx.request_repaint();
    let Ok(answer) = rx.recv_timeout(Duration::from_secs(20)) else {
        return error(&stream, 503, "The desktop app did not answer. Keep it open.");
    };
    // Keep directory I/O on the existing connection thread.
    match answer.and_then(Answer::resolve) {
        Ok(value) => sealed_reply(200, &value),
        Err(message) => sealed_reply(400, &json!({ "error": message })),
    }
}

/// "iPhone · Safari", "Android · Chrome"…: enough to tell phones apart in the
/// desktop's list. Only names from a fixed set, never the raw header.
fn device_label(agent: &str) -> String {
    let system = [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Windows", "Windows"), ("Mac OS X", "Mac"), ("Linux", "Linux")]
        .iter()
        .find(|(needle, _)| agent.contains(needle))
        .map_or("", |(_, name)| *name);
    // Order matters: Edge and Opera also say Chrome, and Chrome also says Safari.
    let browser = [("EdgA/", "Edge"), ("Edg/", "Edge"), ("OPR/", "Opera"), ("SamsungBrowser/", "Samsung Internet"), ("Firefox/", "Firefox"), ("FxiOS/", "Firefox"), ("CriOS/", "Chrome"), ("Chrome/", "Chrome"), ("Safari/", "Safari")]
        .iter()
        .find(|(needle, _)| agent.contains(needle))
        .map_or("", |(_, name)| *name);
    match (system, browser) {
        ("", "") => String::new(),
        (s, "") => s.to_owned(),
        ("", b) => b.to_owned(),
        (s, b) => format!("{s} · {b}"),
    }
}

fn login_error(stream: &TcpStream, error: LoginError) {
    match error {
        LoginError::Denied(left) => json_reply(stream, 401, &json!({ "error": "Wrong key", "left": left }), ""),
        LoginError::Slow(seconds) => json_reply(
            stream,
            429,
            &json!({ "error": "Too many attempts", "retry": seconds }),
            &format!("Retry-After: {seconds}\r\n"),
        ),
        LoginError::Locked => self::error(stream, 423, "Login closed. Generate a new key on the computer."),
    }
}

#[derive(Deserialize)]
struct Target {
    project: String,
    #[serde(default)]
    chat: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    approve: bool,
    #[serde(default)]
    access: String,
}

/// The app command for a decrypted call to `path` with `args`.
fn command_for(path: &str, args: &Value) -> Result<Command, u16> {
    let body = || serde_json::from_value::<Target>(args.clone()).map_err(|_| 400u16);
    let chat = |t: &Target| t.chat.clone().filter(|c| !c.is_empty()).ok_or(400u16);
    let text = |name: &str| args[name].as_str().map(str::to_owned).ok_or(400u16);
    Ok(match path {
        "/api/state" => Command::State,
        "/api/skills" => Command::Skills,
        "/api/rea-files" => Command::ReaFiles {
            project: text("project")?,
            path: text("path")?,
            filter: match args.get("filter") {
                None => String::new(),
                Some(Value::String(s)) if s.len() <= 64 => s.clone(),
                _ => return Err(400),
            },
            query: match args.get("query") {
                None => String::new(),
                Some(Value::String(q)) if q.len() <= 1024 => q.clone(),
                _ => return Err(400),
            },
        },
        "/api/rea-page" => {
            let number = |key: &str| args[key].as_u64().and_then(|v| usize::try_from(v).ok()).ok_or(400u16);
            let version = text("version")?;
            if version.len() != 16 || !version.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(400); }
            Command::ReaPage { project: text("project")?, chat: text("chat")?, index: number("index")?, version, page: number("page")? }
        }
        "/api/chat" => Command::Chat { project: text("project")?, chat: text("chat")?, since: args["v"].as_u64().unwrap_or(0),
            before: match args.get("before") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_u64().and_then(|v| usize::try_from(v).ok()).filter(|v| *v > 0).ok_or(400u16)?),
            },
        },
        "/api/send" => {
            let t = body()?;
            if t.text.trim().is_empty() {
                return Err(400);
            }
            Command::Send { chat: t.chat.clone().filter(|c| !c.is_empty()), project: t.project, text: t.text }
        }
        "/api/reply" => {
            let t = body()?;
            Command::Reply { chat: chat(&t)?, project: t.project, text: t.text }
        }
        "/api/decide" => {
            let t = body()?;
            Command::Decide { chat: chat(&t)?, project: t.project, index: t.index, approve: t.approve }
        }
        "/api/approve-all" => {
            let t = body()?;
            Command::ApproveAll { chat: chat(&t)?, project: t.project }
        }
        "/api/cancel" => {
            let t = body()?;
            Command::Cancel { chat: chat(&t)?, project: t.project }
        }
        "/api/new-chat" => Command::NewChat { project: body()?.project },
        "/api/rename-chat" => {
            let t = body()?;
            let title = t.text.trim().chars().take(120).collect::<String>();
            if title.is_empty() {
                return Err(400);
            }
            Command::RenameChat { chat: chat(&t)?, project: t.project, title }
        }
        "/api/delete-chat" => {
            let t = body()?;
            Command::DeleteChat { chat: chat(&t)?, project: t.project }
        }
        "/api/access" => {
            let t = body()?;
            Command::Access(t.access)
        }
        _ => return Err(404),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::mobile::auth::{hex, hmac_sha256, normalize_key, sha256};

    fn send(port: u16, raw: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    fn body(response: &str) -> Value {
        serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap()
    }

    #[test]
    fn chats_can_be_renamed_and_deleted_from_the_phone() {
        let rename = command_for("/api/rename-chat", &json!({ "project": "p", "chat": "c", "text": "  Nuevo nombre  " }));
        assert!(matches!(rename, Ok(Command::RenameChat { ref title, .. }) if title == "Nuevo nombre"));
        assert!(matches!(command_for("/api/rename-chat", &json!({ "project": "p", "chat": "c", "text": "   " })), Err(400)));
        assert!(matches!(command_for("/api/delete-chat", &json!({ "project": "p", "chat": "c" })), Ok(Command::DeleteChat { .. })));
        assert!(matches!(command_for("/api/delete-chat", &json!({ "project": "p" })), Err(400)));
    }

    #[test]
    fn the_page_uses_the_desktop_language() {
        assert!(page(true).starts_with("<!doctype html>\n<html lang=\"es\">"));
        assert!(page(false).starts_with("<!doctype html>\n<html lang=\"en\">"));
        assert!(page(false).contains("id=\"intro\""));
        assert!(page(true).contains("id=\"tools-btn\""));
        assert!(page(true).contains("id=\"tools-chip\""));
        assert!(SCRIPT.contains("@rea"));
    }

    #[test]
    fn chat_history_cursor_must_be_a_positive_integer() {
        for invalid in [json!(0), json!(-1), json!("24"), json!(1.5)] {
            assert!(matches!(command_for("/api/chat", &json!({"project":"p","chat":"c","before":invalid})), Err(400)));
        }
        assert!(matches!(command_for("/api/chat", &json!({"project":"p","chat":"c","before":24})), Ok(Command::Chat { before: Some(24), .. })));
    }

    #[test]
    fn rea_report_page_validates_message_and_cursor() {
        let request = json!({"project":"p","chat":"c","index":42,"version":"0123456789abcdef","page":0});
        assert!(matches!(command_for("/api/rea-page", &request), Ok(Command::ReaPage { index:42, page:0, .. })));
        for (key, value) in [("index",json!(-1)),("page",json!(1.2)),("version",json!("changed")),("chat",Value::Null)] {
            let mut invalid = request.clone();
            invalid[key] = value;
            assert!(matches!(command_for("/api/rea-page", &invalid), Err(400)));
        }
    }

    #[test]
    fn rea_file_picker_requires_a_project_and_path() {
        assert!(matches!(command_for("/api/rea-files", &json!({"project":"p", "path":"/workspace"})), Ok(Command::ReaFiles { .. })));
        assert!(matches!(command_for("/api/rea-files", &json!({"project":"p"})), Err(400)));
    }

    #[test]
    fn device_labels_name_the_phone_and_browser() {
        assert_eq!(device_label("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36"), "Android · Chrome");
        assert_eq!(device_label("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1"), "iPhone · Safari");
        assert_eq!(device_label("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36 Edg/131.0"), "Windows · Edge");
        assert_eq!(device_label("<script>"), "");
    }

    #[test]
    fn login_challenge_session_and_guards_work_end_to_end() {
        let key = crate::mobile::auth::new_key();
        let (tx, rx) = mpsc::channel::<Call>();
        let server = Server::start(&key, tx, egui::Context::default(), Arc::new(AtomicBool::new(true))).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_owned();
        std::fs::write(root.join("My Notes.apk"), []).unwrap();
        std::fs::write(root.join("Other.apk"), []).unwrap();
        std::thread::spawn(move || {
            for call in rx {
                let answer = match call.command {
                    Command::ReaFiles { path, query, filter, .. } => {
                        let _ = call.reply.send(Ok(Answer::ReaFiles { root: root.clone(), path, query, filter }));
                        continue;
                    }
                    Command::Send { text, .. } => json!({ "echo": text }),
                    _ => json!({ "projects": [] }),
                };
                let _ = call.reply.send(Ok(Answer::Ready(answer)));
            }
        });
        let port = server.port;
        let host = format!("127.0.0.1:{port}");

        let page = send(port, &format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains("Content-Security-Policy: default-src 'none'"));
        assert!(page.contains("X-Frame-Options: DENY"));
        assert!(page.contains("<svg id=\"intro\"") && page.contains("id=\"subtitle\""));
        assert!(!page.contains("<!--intro-->"));

        // DNS rebinding: an unknown Host is refused.
        assert!(send(port, "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n").starts_with("HTTP/1.1 421"));
        // No session, no data.
        assert!(send(port, &format!("POST /api/state HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nContent-Length: 2\r\n\r\n{{}}")).starts_with("HTTP/1.1 401"));

        let challenge = body(&send(port, &format!("GET /api/challenge HTTP/1.1\r\nHost: {host}\r\n\r\n")));
        let salt = challenge["salt"].as_str().unwrap();
        let nonce = challenge["nonce"].as_str().unwrap();
        let unhex = |s: &str| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect::<Vec<u8>>();
        let verifier = sha256(&[&unhex(salt), normalize_key(&key).as_bytes()]);
        let proof = hex(&hmac_sha256(&verifier, &unhex(nonce)));
        let login_body = json!({ "nonce": nonce, "proof": proof }).to_string();

        // A cross-site POST without the app header is refused before the key is checked.
        let forged = send(port, &format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n{login_body}", login_body.len()));
        assert!(forged.starts_with("HTTP/1.1 403"), "{forged}");
        let evil_origin = send(port, &format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nOrigin: https://evil.example\r\nContent-Length: {}\r\n\r\n{login_body}", login_body.len()));
        assert!(evil_origin.starts_with("HTTP/1.1 403"), "{evil_origin}");

        let login = send(port, &format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nOrigin: http://{host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{login_body}", login_body.len()));
        assert!(login.starts_with("HTTP/1.1 200"), "{login}");
        let cookie = login.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap();
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
        let token = cookie.split(';').next().unwrap();

        // The same proof cannot be replayed.
        let replay = send(port, &format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nContent-Length: {}\r\n\r\n{login_body}", login_body.len()));
        assert!(replay.starts_with("HTTP/1.1 401"), "{replay}");

        // From here on every call is end-to-end encrypted with the session key,
        // which the phone derives from the verifier exactly as the app does.
        let session = e2e::session_key(&verifier, &unhex(nonce));
        let post = |path: &str, sealed: &Value| {
            let raw = sealed.to_string();
            send(port, &format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nCookie: {token}\r\nContent-Length: {}\r\n\r\n{raw}", raw.len()))
        };
        let call = |path: &str, seq: u64, args: Value| post(path, &e2e::seal(&session, &e2e::request_aad(path), json!({ "seq": seq, "args": args }).to_string().as_bytes()));
        let open = |path: &str, seq: u64, response: &str| -> Value {
            let plain = e2e::open(&session, &e2e::response_aad(path, seq), response.split("\r\n\r\n").nth(1).unwrap().as_bytes()).expect("reply opens");
            serde_json::from_slice(&plain).unwrap()
        };

        let state = call("/api/state", 1, json!({}));
        assert!(state.starts_with("HTTP/1.1 200"), "{state}");
        assert!(!state.contains("projects"), "the reply travels encrypted: {state}");
        assert_eq!(open("/api/state", 1, &state)["projects"], json!([]));

        // What the phone types is never visible on the wire, in either direction.
        let secret = "Crea el panel de pagos secreto";
        let sealed = e2e::seal(&session, &e2e::request_aad("/api/send"), json!({ "seq": 2, "args": { "project": "p", "text": secret } }).to_string().as_bytes());
        assert!(!sealed.to_string().contains("pagos"));
        let sent = post("/api/send", &sealed);
        assert!(sent.starts_with("HTTP/1.1 200") && !sent.contains("pagos"), "{sent}");
        assert_eq!(open("/api/send", 2, &sent)["echo"], json!(secret));

        // A captured request cannot be sent again, nor aimed at another endpoint.
        assert!(post("/api/send", &sealed).starts_with("HTTP/1.1 409"));
        assert!(post("/api/reply", &sealed).starts_with("HTTP/1.1 400"));
        // A key that is not this session's (a guess, or another login) opens nothing.
        let stranger = e2e::seal(&[9; 32], &e2e::request_aad("/api/state"), br#"{"seq":3,"args":{}}"#);
        assert!(post("/api/state", &stranger).starts_with("HTTP/1.1 400"));
        // Plain JSON is no longer accepted.
        assert!(post("/api/state", &json!({ "seq": 4, "args": {} })).starts_with("HTTP/1.1 400"));
        // Reads are POST only, so nothing ends up in a URL.
        assert!(send(port, &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nCookie: {token}\r\n\r\n")).starts_with("HTTP/1.1 405"));

        let endpoint = "/api/rea-files";
        let listing = call(endpoint, 3, json!({"project":"p","path":"/workspace","query":"notes"}));
        assert!(listing.starts_with("HTTP/1.1 200") && !listing.contains("Notes.apk"));
        let files = open(endpoint, 3, &listing);
        assert_eq!(files["entries"].as_array().unwrap().len(), 1);
        assert_eq!(files["entries"][0]["path"], "/workspace/My Notes.apk");
        let denied = call(endpoint, 4, json!({"project":"p","path":"/workspace/.."}));
        assert!(denied.starts_with("HTTP/1.1 400"));
        assert!(open(endpoint, 4, &denied)["error"].is_string());

        // Bodies over the limit are refused.
        let big = send(port, &format!("POST /api/send HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nCookie: {token}\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1));
        assert!(big.starts_with("HTTP/1.1 413"), "{big}");

        let logout = send(port, &format!("POST /api/logout HTTP/1.1\r\nHost: {host}\r\nX-PWA: 1\r\nCookie: {token}\r\nContent-Length: 2\r\n\r\n{{}}"));
        assert!(logout.starts_with("HTTP/1.1 200"));
        assert!(call("/api/state", 5, json!({})).starts_with("HTTP/1.1 401"));
    }

    /// Manual check with the network: installs cloudflared if needed, opens a real
    /// quick tunnel and keeps it up for `PWA_TUNNEL_SECONDS` (default 120) with
    /// sample data (`PWA_LOCAL_ONLY=1` skips the tunnel). Run with
    /// `cargo test live_tunnel -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the internet and opens a public tunnel"]
    fn live_tunnel() {
        let key = crate::mobile::auth::new_key();
        let (tx, rx) = mpsc::channel::<Call>();
        let server = Server::start(&key, tx, egui::Context::default(), Arc::new(AtomicBool::new(true))).unwrap();
        std::thread::spawn(move || {
            for call in rx {
                let answer = match call.command {
                    Command::State => json!({ "projects": [{ "id": "p", "name": "demo-project", "chats": [{ "id": "c", "title": "Landing page", "updated": crate::history::timestamp(), "phase": "awaiting_response" }] }], "selected_project": "p", "selected_chat": "c", "access": "approval" }),
                    // The same discovery the app uses: the skills installed on this computer.
                    Command::Skills => json!({ "skills": crate::skills::discover(None).iter().map(|s| json!({ "name": s.name, "description": s.description })).collect::<Vec<_>>() }),
                    Command::Chat { .. } => json!({ "v": 1, "title": "Landing page", "phase": "awaiting_response", "messages": [
                        { "role": "user", "content": "Crea una landing page en index.html" },
                        { "role": "assistant", "content": "Voy a crear **index.html** con:\n\n- Hero\n- Precios\n\n```html\n<h1>Hola</h1>\n```" },
                        { "role": "tool", "name": "read", "content": "index.html not found", "failed": false }
                    ], "pending_prompt": "PROMPT DEMO\n".repeat(40), "review": null }),
                    _ => json!({ "ok": true, "chat": "c", "prompt": "PROMPT DEMO" }),
                };
                let _ = call.reply.send(Ok(Answer::Ready(answer)));
            }
        });
        let seconds = std::env::var("PWA_TUNNEL_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(120);
        if std::env::var_os("PWA_LOCAL_ONLY").is_some() {
            println!("KEY: {key}\nLOCAL: http://127.0.0.1:{}", server.port);
            std::thread::sleep(Duration::from_secs(seconds));
            return;
        }
        let dir = crate::history::data_dir().unwrap().join("Programming-with-anything").join("tools");
        let program = super::super::tunnel::ensure(&dir, &|stage| println!("stage: {stage:?}")).unwrap();
        println!("cloudflared: {}", program.display());
        let mut tunnel = super::super::tunnel::Tunnel::open(&program, server.port).unwrap();
        server.set_public_url(&tunnel.url);
        println!("ISSUED: {}", tunnel.url);
        let started = std::time::Instant::now();
        let public = tunnel.wait_until_public(&|| true);
        println!("PUBLIC: {public} after {:?}", started.elapsed());
        println!("URL: {}\nKEY: {key}\nLOCAL: http://127.0.0.1:{}", tunnel.url, server.port);
        std::thread::sleep(Duration::from_secs(seconds));
        drop(tunnel);
    }
}

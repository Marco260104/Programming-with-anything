# Architecture

Programming with anything is a single native Rust binary built with [eframe/egui](https://github.com/emilk/egui). There is no browser, extension or background service: the person moves prompts and replies between the app and an AI chat by copy and paste. Optional mobile access (below) opens a temporary tunnel only while the person turns it on.

## Modules (`src/`)

| Module | Responsibility |
| --- | --- |
| `main.rs` | Creates the frameless window (custom title bar), icon and the `App`. |
| `app.rs` | All screens: top bar with window controls, project sidebar with several chats per project, timeline, prompt/reply cards, approval card, composer, access picker, files panel, terminal panel, settings. |
| `widgets.rs` | Custom-drawn buttons, pills, rows and cards that reproduce the earlier Electron design. |
| `theme.rs` | Design tokens (palette, radii, sizes, `--text-scale` 1.15), font loading (Segoe UI Variable, Cascadia Mono, Phosphor icons) and egui visuals. |
| `flow.rs` | The manual exchange: start a request, read a pasted reply, decide which steps run under the access mode, collect results and build the next packet. |
| `exchange.rs` | Prompt building: working contract, tool guide, standing instructions, project tree, conversation summary, skills and `AGENTS.md`. |
| `actions.rs` | Parses ```` ```programming-with-anything-tool ```` fences and runs `read`, `find`, `apply_patch`, `exec_command`, `update_plan`; formats ```` ```programming-with-anything-result ```` blocks. |
| `skills.rs` | Discovers `SKILL.md` skills on the computer and in the project. |
| `history.rs` | Persistent workspace (projects → chats → messages, settings, imported skills), atomic saves, single-instance lock, legacy import. |
| `terminal.rs` | A simple piped shell for the terminal panel. |
| `mobile/` | Mobile access: `auth.rs` (access key, SHA-256 verifier, HMAC challenge, sessions, attempt limits), `e2e.rs` (AES-256-GCM end-to-end encryption of API calls), `server.rs` (HTTP/1.1 server on 127.0.0.1 with the embedded `web/` site and JSON API), `tunnel.rs` (finds or installs a SHA-256-verified `cloudflared` and opens a quick tunnel). The site is served in the desktop app's language. |
| `app/mobile_view.rs` | The "Mobile access" top-bar button and dialog (QR, link, key), and the answers to phone requests on the window's update loop. |
| `splash.rs` | Launch animation: rasterizes each glyph of `brand/intro.svg` with resvg and replays the original CSS keyframes. |

## Portable distribution

`scripts/build-portable.ps1` builds the Windows x64 binary and packages it with its license notices and a SHA-256 checksum. The executable runs from the extracted directory and keeps workspace data in the Windows user profile.

## Brand assets

`brand/Logotipo.png` (mark) and `brand/Logotipo2.png` (wordmark with slogan) are the sources. `scripts/brand-assets.py` derives the light and dark variants and the app icon in `assets/`.

## The exchange

```
request ──► exchange::build_packet ──► copy to clipboard ──► (person pastes in an AI chat)
                                                                     │
next packet ◄── flow::finish_steps ◄── actions::execute ◄── flow::read_reply ◄── pasted reply
```

- A chat with earlier messages carries `RECENT CONVERSATION SUMMARY` (original request plus the last 12 exchanges, bounded to 8,000 characters). A new chat carries none.
- `Access::ReadOnly` uses the read-only packet, which offers only `read` and `find`.
- `Access::Approval` holds `apply_patch` and `exec_command` until the person approves or skips each one; `Access::Full` runs them directly. Steps run in the order the agent wrote them, on a worker thread.
- A cut-off tool fence produces an `INCOMPLETE_TOOL` notice to send back instead of running anything.

## Security boundaries

- File tools resolve every path under the project root (`/workspace`), reject traversal, absolute host paths and `.git`, and check all patch targets before writing any.
- `exec_command` runs PowerShell (or `sh`) in the project folder with the user's normal permissions, a 120 s default timeout (600 s maximum) and output capped at 40,000 characters. It is not an operating-system sandbox.
- Data is stored only in the local workspace file. Nothing is sent over the network by the app unless mobile access is on.
- Mobile access binds only to 127.0.0.1; `cloudflared` publishes it at a random `*.trycloudflare.com` address. The key (100 bits) is kept only as `SHA-256(salt ‖ key)`; the phone proves it with `HMAC-SHA-256` over a single-use nonce, so the key never crosses the network and a captured proof cannot be replayed. Sessions use a random HttpOnly, Secure, SameSite=Strict cookie stored server-side as SHA-256. After sign-in every API call and reply is end-to-end encrypted with AES-256-GCM under a session key that both ends derive as `HMAC-SHA-256(verifier, "pwa-e2e-v1" ‖ login nonce)`, so it never crosses the network and Cloudflare carries only ciphertext; the additional data binds each request to its endpoint and each reply to its request, and a per-session sequence number makes every request single-use. The site's code itself still arrives through the tunnel, so the encryption protects against reading and recording traffic, not against a tunnel that rewrites the page. The browser keeps the session key until sign-out or until the session expires, so closing it does not sign the phone out. Five failed proofs (the site shows how many tries are left) slow a client for 15 minutes and thirty close the login until a new key is made. The server checks Host (DNS rebinding), Origin and a custom header on POST (CSRF), caps headers and bodies, and sends a strict CSP. Stopping access or closing the app ends the tunnel, server and sessions; access also stops after the chosen idle time (`mobile_idle_minutes`, 0 = never), and on start the app stops any `cloudflared` from its tools folder left by a forced close, unless another window of the app is open. The desktop lists signed-in devices by a short handle (not the cookie) with a browser and system label from a fixed list, and can sign each out.
- `cloudflared` comes from Cloudflare's GitHub releases over HTTPS and is used only when its SHA-256 matches the digest GitHub publishes; the installed copy is re-hashed before every start.

## Tests

`cargo test` covers reply parsing, path sandboxing, patch validation, prompt framing against recorded Electron behaviour (`rust/app-cases/`), the summary rule, access modes and skill discovery.

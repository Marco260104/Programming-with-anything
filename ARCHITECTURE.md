# Architecture

Programming with anything is a single native Rust binary built with [eframe/egui](https://github.com/emilk/egui). There is no browser, extension, IPC bridge or background service: the person moves prompts and replies between the app and an AI chat by copy and paste.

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
| `splash.rs` | Launch animation: rasterizes each glyph of `brand/intro.svg` with resvg and replays the original CSS keyframes. |

## Installer (`installer/`)

A second crate in the workspace builds `Programming-with-anything-Setup-x64.exe`, which embeds the release app. It installs per user to `%LOCALAPPDATA%\Programs\Programming-with-anything` (no administrator rights), creates Start menu and desktop shortcuts, and registers an uninstall entry under `HKCU`. The copied `uninstall.exe` removes the files, shortcuts and entry and keeps the user's workspace data. `scripts/build-installer.ps1` builds both crates and writes `dist/` with `SHA256SUMS.txt`.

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
- Data is stored only in the local workspace file. Nothing is sent over the network by the app.

## Tests

`cargo test` covers reply parsing, path sandboxing, patch validation, prompt framing against recorded Electron behaviour (`rust/app-cases/`), the summary rule, access modes and skill discovery.

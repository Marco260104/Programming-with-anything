# Changelog

For native releases after 0.2.0, see the [release notes](https://github.com/Marco260104/Programming-with-anything/releases). The [Electron archive](docs/changelog-electron.md) covers versions 0.1.0 through 0.1.18.

Programming with anything is licensed under the Apache License 2.0. See [LICENSE](LICENSE).

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-10

### Changed

- Rewrite Programming with anything as a single native Rust application (eframe/egui) that keeps the earlier design: custom title bar, sidebar, composer, fonts, colours and icon sizes.
- Replace provider automation with a manual exchange: the app builds the full prompt (instructions, project tree, `AGENTS.md`, skills, response format), the person pastes it into any AI chat, then pastes the reply back to run its tools.
- Keep only project chats; a project holds any number of chats. Existing chats send a summary of the earlier conversation, new chats send none.
- Replace the model picker with the access level: Full access, Run with approval, or Read only.

### Added

- Mobile access: a "Mobile access" button opens a temporary Cloudflare tunnel (installing a SHA-256-verified `cloudflared` when needed) to a lightweight mobile site where a phone signs in with a one-time key and works with the same projects and chats: send requests, copy prompts, paste replies, approve or skip steps, and pick skills. Everything sent between the phone and the computer after sign-in is end-to-end encrypted with AES-256-GCM.
- Mobile access lists the signed-in devices and can sign one or all of them out, turns itself off after a chosen idle time (or never), and tells the computer when a phone signs in or a wrong key is used. Tunnels left by a forced close are stopped on the next start.
- The mobile site shows what each edit changed (files, added and removed lines), can search, rename and delete chats, and has a light theme that follows the phone or is picked from the menu.
- Typing `/` in the composer opens the skills menu, filtered as you type; arrows, Enter or Tab and Esc work from the keyboard.
- The mobile site opens in the desktop app's language instead of the phone's, and reloads to follow it when the language changes on the computer.

### Removed

- The Electron app, the browser companion extension, the integrated browser, provider sessions and API connections.
- Leftovers no screen uses any more: the unused plan-only prompt, unread fields and helpers, two unused logo files and the Electron-era `DESIGN.md`.

# Changelog

All notable Programming with anything changes are documented here.

Programming with anything is licensed under the Apache License 2.0. See [LICENSE](LICENSE).

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - Unreleased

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

## [0.1.18] - 2026-10-31

### Fixed

- Use the multi-size Programming with anything ICO for packaged Windows taskbar windows and assign the installed app a fresh Windows shell identity so cached Electron artwork is not reused.

## [0.1.17] - 2026-10-30

### Fixed

- Reconnect the desktop app to the browser extension before checking provider tabs, and wait briefly for the authenticated wake-channel acknowledgement.
- Replace a wake socket that remains stuck while connecting so a temporary browser interruption does not leave the app appearing disconnected.

## [0.1.16] - 2026-10-30

### Fixed

- Reset DeepSeek's idle and stall detection after its Continue control is activated, giving resumed answers a full generation window to appear.
- Keep the working indicator attached to the active long-running turn through intermediate replies and delayed provider snapshots.
- Queue new messages behind an active turn without replacing its Stop control or showing a duplicate sent message.
- Hide provider-idle diagnostics behind a same-chat Continue action after safe automatic recovery attempts are exhausted.
- Refresh the provider connection immediately when returning to an already-open DeepSeek tab, and check that active tab before older chat tabs.
- Automatically retry the browser wake channel after socket creation, heartbeat, or send failures instead of waiting for another user action.
- Correct the enlarged desktop icon and social-link hit targets.

## [0.1.15] - 2026-10-30

### Changed

- Enlarge the Programming with anything mark in generated desktop and extension icons so it remains legible in small taskbar and launcher sizes.
- Link the top-bar GitHub and Telegram buttons to the Programming with anything community destinations.
- Clarify API model routes for OpenAI, OpenRouter, DeepSeek, and compatible endpoints, plus project-size guidance for corporate use.
- Let users configure an OpenAI-compatible API endpoint's name, request paths, authentication header/prefix, and securely stored extra headers.
- Update the English privacy policy and terms in the repository and in the app.
- Publish the Windows installer without a signing requirement while trusted signing remains deferred; Windows may show a SmartScreen warning.

## [0.1.14] - 2026-10-29

### Fixed

- Import the URL helper used by the release assembler's command-line entry point so CircleCI can assemble and verify all installer artifacts.
- Carry forward the bounded macOS Keychain startup check and retry backoff from the unpublishable v0.1.13 build.

## [0.1.13] - 2026-10-29

### Fixed

- Bound macOS Keychain startup checks and back off retries when the native credential prompt does not respond, so a stalled Keychain no longer holds the app's initial state indefinitely.
- Keep macOS startup smoke-test diagnostics available through debug-only startup phase markers.

## [0.1.12] - 2026-10-29

### Fixed

- Add debug-only startup phase markers to the macOS packaged-app smoke test so an incomplete initial renderer state can be traced to its exact startup dependency.

## [0.1.11] - 2026-10-29

### Fixed

- Load the integrated browser toolbar from its nested renderer output path in packaged builds, fixing the missing-page error that prevented the macOS Intel startup smoke test from reaching its ready state.
- Keep the macOS Intel launch smoke test enabled under Rosetta so the release pipeline verifies the actual packaged app, not just its bundle metadata.

## [0.1.10] - 2026-10-29

### Fixed

- Verify the macOS Intel DMG, ZIP, bundle metadata, executable permissions, and thin Intel binaries on Apple Silicon CI without relying on a flaky Rosetta GUI launch. Native macOS GUI startup remains smoke-tested on ARM64 and on Intel hosts.

## [0.1.9] - 2026-10-29

### Fixed

- Use CircleCI's preinstalled supported Node.js runtime on Windows instead of downloading an MSI during the release build.
- Allow additional startup time for the macOS Intel app smoke test when it runs under Rosetta on Apple Silicon.

## [0.1.8] - 2026-10-29

### Fixed

- Included PDF.js in the app package for main-process PDF text extraction and added a packaged-runtime check for it.

## [0.1.7] - 2026-10-29

### Fixed

- Matched the Linux installer smoke test to the desktop-entry filename generated from the app's configured desktop name.

## [0.1.6] - 2026-10-29

### Fixed

- Prevented CircleCI's internal build number from changing the version embedded in Windows, macOS, and Linux installer packages.

## [0.1.5] - 2026-10-29

### Fixed

- Kept macOS bundle build versions aligned with the public release version in CircleCI.
- Added explicit Linux installer smoke-test diagnostics so a failed package or app launch includes its captured output.

## [0.1.4] - 2026-10-29

### Fixed

- Made the macOS UI snapshot type accessible to the helper files that store and read snapshots.
- Included the Linux maintainer metadata fix in the next full installer build.

## [0.1.3] - 2026-10-29

### Fixed

- Added non-personal maintainer metadata required to package Linux DEB installers.

## [0.1.2] - 2026-10-29

### Added

- CircleCI release automation for Windows, macOS, and Linux installers across supported processor architectures.
- Direct links to the latest stable installers and SHA-256 checksums.

### Changed

- Prepared the first public installer release with aligned desktop, extension, and package versions.

## [0.1.1] - 2026-10-29

### Added

- Installers for Windows, macOS, and Linux, with SHA-256 checksums in the GitHub release.
- Direct platform download links in the README.

### Changed

- Improved project-chat context recovery, attachment handling, and Markdown rendering.
- Refined plan-mode feedback and project-chat loading states.

## [0.1.0] - 2026-10-12

### Added

- Desktop workspace with signed-in browser sessions for DeepSeek, Kimi, Qwen, and Z AI.
- Integrated browser companion that is bundled and refreshed by the app.
- Local projects, terminal, bounded file operations, and durable conversation history.
- Provider and API conversation routes with delivery receipts.
- Optional workers, Goal, Loop, plans, plugins, and desktop capabilities.
- Domain-oriented backend modules with explicit renderer and preload boundaries.

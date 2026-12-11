<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/wordmark-white.png">
    <img src="brand/wordmark.png" alt="Programming with anything" width="520">
  </picture>
</p>

<h1 align="center">Programming with anything</h1>

<p align="center"><strong>A light, native harness for coding with any AI chat.</strong></p>
<p align="center">Pick a project folder, copy a ready-made prompt into the assistant you already use, paste its reply back, and let the app apply the edits and run the commands — under the access level you choose.</p>

<p align="center">
  <a href="https://github.com/Marco260104/Programming-with-anything">Source</a> ·
  <a href="https://t.me/neura_flok">Telegram community</a> ·
  <a href="https://github.com/Marco260104/Programming-with-anything/releases">Releases</a> ·
  <a href="docs/setup.md">Setup guide</a> ·
  <a href="https://github.com/Marco260104/Programming-with-anything/issues">Report an issue</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2f9e75?style=flat-square" alt="Apache 2.0 license"></a>
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-59636e?style=flat-square" alt="Built with Rust and egui">
</p>

## How it works

1. **Add a project folder.** Each project holds as many chats as you need.
2. **Ask for something.** The app builds the full prompt: working instructions, the project tree, `AGENTS.md`, any skills you mention with `/name`, the response format, and your request. In an existing chat it also adds a summary of the earlier conversation; a new chat starts without one.
3. **Copy it into any AI chat** (DeepSeek, ChatGPT, Claude, Kimi, Qwen, a local model…).
4. **Paste the reply back.** The app reads the agent's tool calls — `read`, `find`, `apply_patch`, `exec_command`, `update_plan` — and runs them in the project.
5. **Copy the results back** to the agent and repeat until it answers without tools.

### Access levels

| Mode | Behaviour |
| --- | --- |
| **Full access** | Edits files and runs commands without asking. |
| **Run with approval** (default) | Every edit and command shows its diff or command line and waits for *Approve* or *Skip*. |
| **Read only** | Only `read` and `find` run; edits and commands are refused and the agent is told why. |

File tools are confined to the project folder (`/workspace`), refuse `..` and `.git`, and validate every patch target before writing.

### Also included

- A built-in terminal and a file explorer with preview.
- Skills discovered from `~/.agents/skills`, `~/.claude/skills`, `~/.programming-with-anything/skills` and the project's own skill folders.
- Standing instructions, reply language, dark and light themes.
- Import of projects and chats from the earlier Electron version.
- A short launch animation of the wordmark (click or press a key to skip).

Everything is stored locally in `%APPDATA%\Programming-with-anything\native\workspace.json` (or the platform equivalent). The app has no account, telemetry or network service of its own.

## Download for Windows

[Download the Windows x64 portable ZIP](https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-Windows-x64.zip), extract it to a folder, and open `programming-with-anything.exe`. The app runs without installation or administrator rights.

To update, close the app and extract the new version. Projects and chats stay in the same Windows user profile. If you are switching from the earlier NEURAFLOK desktop app, download the ZIP manually. The native app can import compatible projects and chats from that version.

The portable executable is unsigned, so Windows SmartScreen may still show a warning. You can verify the ZIP against `SHA256SUMS.txt` on the [release page](https://github.com/Marco260104/Programming-with-anything/releases/latest).

## Build from source

Requires Rust 1.92 or newer.

```sh
cargo run              # development build
cargo test             # unit tests
cargo build --release  # optimized binary in target/release/
```

Build the Windows x64 portable ZIP and its SHA-256 checksum in `dist/`:

```powershell
powershell -File scripts/build-portable.ps1
```

Regenerate the third-party notices after changing dependencies:

```sh
python scripts/third-party-notices.py
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for the module map and [CONTRIBUTING.md](CONTRIBUTING.md) for pull request requirements.

## Privacy and security

Prompts leave your computer only when you paste them into an assistant yourself, and that assistant's terms apply. Commands run with your normal user permissions; review them before approving. Read the [privacy policy](PRIVACY.md), [security policy](SECURITY.md) and [terms of use](TERMS.md).

## Contributing

Pull requests target `develop`. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

## Credits

**Creator and maintainer:** [Marco Torres (@Marco260104)](https://github.com/Marco260104). Contributors are listed in the [GitHub contributors graph](https://github.com/Marco260104/Programming-with-anything/graphs/contributors). Third-party components keep their own licenses; see [NOTICE](NOTICE) and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## License

Distributed under the [Apache License 2.0](LICENSE). Copyright © 2026 Programming with anything contributors.

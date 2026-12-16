# Setup and help

[Back to Programming with anything](../README.md)

## Quick start

1. On Windows x64, [run the portable EXE](https://github.com/Marco260104/Programming-with-anything/releases/latest/download/programming-with-anything.exe) or use the ZIP. For macOS and Linux, choose your [platform package](../README.md#portable-downloads). To use the Windows ZIP, [download the Windows x64 portable ZIP](https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-Windows-x64.zip), extract it, and open `programming-with-anything.exe`.
2. Select **+** next to **Proyectos / Projects** and choose a project folder.
3. Choose an access level in the composer: **Full access**, **Run with approval** or **Read only**.
4. Write a request and send it. The full prompt is copied to the clipboard.
5. Paste it into any AI chat, copy the whole reply, and paste it into the **Agent reply** box. Select **Process reply**.
6. Approve or skip edits and commands as needed. When they finish, the results are copied; paste them back into the chat. Repeat until the agent answers without tools.

## Chats and context

A project can hold any number of chats. A new chat starts without history. In an existing chat the prompt includes a summary of the earlier conversation so the agent keeps the context.

## Skills

Start a message with `/name` (or pick one from **Habilidades / Skills**) to include a skill. Skills are found in `~/.agents/skills`, `~/.claude/skills`, `~/.programming-with-anything/skills`, `C:\ProgramData\Programming-with-anything\skills`, and in the project's `.agents/skills`, `.claude/skills` and `.programming-with-anything/skills`. You can also import a `SKILL.md` in **Settings**.

## Earlier history

**Settings â†’ Previous history** imports projects and chats from the Electron version.

## Troubleshooting

- **"INCOMPLETE_TOOL"**: the reply was cut off. Copy the notice from the card and send it to the agent.
- **A command was refused**: check the access level; **Read only** refuses edits and commands.
- **A path was refused**: tools work only inside the project folder and never in `.git`.

## Build

```sh
cargo run
cargo test
cargo build --release
```

Programming with anything is licensed under the Apache License 2.0.

[Architecture](../ARCHITECTURE.md) Â· [Security](../SECURITY.md) Â· [License](../LICENSE)

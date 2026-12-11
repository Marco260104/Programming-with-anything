# Security policy

## Reporting a vulnerability

Report security issues privately through GitHub's vulnerability reporting for this repository. Include the app version, operating system and a minimal reproduction. Remove account details, personal paths, conversation text, credentials and unredacted diagnostics.

## Security boundaries

- The app never contacts an AI provider. Prompts leave the computer only when the person pastes them somewhere.
- File tools act only inside the selected project folder. They reject `..`, absolute host paths and `.git`, and validate every patch target before writing. These checks constrain the app's tools; they are not an operating-system sandbox.
- `exec_command` and the terminal run with the logged-in user's normal permissions. In **Run with approval** each command waits for approval; in **Read only** commands and edits are refused; **Full access** runs them without asking — use it only with replies you trust.
- A pasted reply is untrusted input. Review diffs and commands before approving them.
- Conversation history is stored unencrypted in the local workspace file and may contain sensitive content.

## Limitations

Release binaries may be unsigned. Verify published checksums before running them. Local path checks do not protect against malware or another process running as the same user.

See [Setup and help](docs/setup.md). Community conduct is described in [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## License

Programming with anything is licensed under the [Apache License 2.0](LICENSE).

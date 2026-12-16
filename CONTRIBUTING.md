# Contributing to Programming with anything

Programming with anything is a native Rust workspace for coding with any AI chat through a manual copy-and-paste exchange. Focus changes on a clear user need and preserve the existing path and access boundaries.

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Development

Building the app requires Rust 1.92 or newer. Node.js and the local Git hooks are optional for a first pull request.

Pick a task from the [roadmap](ROADMAP.md).

```sh
git config core.hooksPath .githooks   # optional: public-history checks (needs Node.js)
cargo run
cargo test
cargo clippy --all-targets
```

After changing dependencies, regenerate the notices with `python scripts/third-party-notices.py`.

## Pull requests

Open a pull request against `develop`, one topic per PR, with **Allow edits by maintainers** turned on. Fill in the template:

- **Why** â€” the root cause or user problem.
- **What changed** â€” the behaviour change, not a file list.
- **Test** â€” the test you added or the checks you ran, or `No test: <reason>`.
- **Screenshots** â€” before and after for interface changes, or `No visual change: <reason>`.

When the tool protocol, prompt framing or a module boundary changes, update [ARCHITECTURE.md](ARCHITECTURE.md) in the same PR.

## Change guidelines

- Keep path checks and access modes intact; add a regression test when changing a trust boundary.
- Keep comments concise and in English.
- Do not include credentials, private conversations, personal paths or generated binaries.
- Preserve third-party attribution; see [LICENSE](LICENSE), [NOTICE](NOTICE) and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## Security reports

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

## License

Contributions are distributed under the Apache License 2.0 (`SPDX-License-Identifier: Apache-2.0`).

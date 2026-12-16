<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/wordmark-white.png">
    <img src="brand/wordmark.png" alt="Programming with anything" width="520">
  </picture>
</p>


<table align="center">
  <tr>
    <td align="center" width="200">
      <img src="docs/assets/platform-icons/windows.svg" height="34" alt="Windows logo"><br>
      <strong>Windows</strong><br>
      <sub>x64</sub><br><br>
      <a href="https://github.com/Marco260104/Programming-with-anything/releases/latest/download/programming-with-anything.exe">Download EXE</a> ·
      <a href="https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-Windows-x64.zip">ZIP</a>
    </td>
    <td align="center" width="200">
      <img src="docs/assets/platform-icons/macos.svg" height="34" alt="Apple logo"><br>
      <strong>macOS</strong><br>
      <sub>Apple silicon · Intel</sub><br><br>
      <a href="https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-macOS-universal.zip">Download ZIP</a>
    </td>
    <td align="center" width="200">
      <img src="docs/assets/platform-icons/linux.svg" height="34" alt="Linux Tux logo"><br>
      <strong>Linux</strong><br>
      <sub>x64 · ARM64</sub><br><br>
      <a href="https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-Linux-x64.tar.gz">x64</a> ·
      <a href="https://github.com/Marco260104/Programming-with-anything/releases/latest/download/Programming-with-anything-Portable-Linux-arm64.tar.gz">ARM64</a>
    </td>
    <td align="center" width="200">
      <img src="docs/assets/platform-icons/mobile.svg" height="34" alt="Mobile phone icon"><br>
      <strong>Mobile</strong><br>
      <sub>Browser access</sub><br><br>
      <a href="#mobile-access">How it works</a>
    </td>
  </tr>
</table>

<p align="center"><strong>A light, native harness for coding with any AI chat.</strong></p>
<p align="center">Pick a project folder, copy a ready-made prompt into the assistant you already use, paste its reply back, and let the app apply the edits and run the commands — under the access level you choose.</p>

<p align="center">
  <a href="https://github.com/Marco260104/Programming-with-anything">Source</a> ·
  <a href="https://t.me/programming_with_anything">Telegram community</a> ·
  <a href="https://github.com/Marco260104/Programming-with-anything/releases">Releases</a> ·
  <a href="docs/setup.md">Setup guide</a> ·
  <a href="https://github.com/Marco260104/Programming-with-anything/issues">Report an issue</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-2f9e75?style=flat-square" alt="Apache 2.0 license"></a>
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-59636e?style=flat-square" alt="Built with Rust and egui">
</p>

> [!WARNING]
> **Use AI models responsibly.** The app only moves text between you and the chat you pick, but every provider has its own terms and limits. Sending a very high volume of requests, running long loops without breaks or sharing one account among many people can get the account rate-limited, suspended or banned. Space out your requests, stay within each provider's limits and follow its terms of use.

## How it works

1. **Add a project folder.** Each project holds as many chats as you need.
2. **Ask for something.** The app builds the full prompt: working instructions, the project tree, `AGENTS.md`, any skills you mention with `/name`, the response format, and your request. In an existing chat it also adds a summary of the earlier conversation; a new chat starts without one.
3. **Copy it into any AI chat** (DeepSeek, ChatGPT, Claude, Kimi, Qwen, a local model…).
4. **Paste the reply back.** The app reads the agent's tool calls and runs them in the project.
5. **Copy the results back** to the agent and repeat until it answers without tools.

```mermaid
flowchart LR
    Request["Request"] --> App["Desktop application"]
    App <-->|"Copy prompts and results<br/>paste responses"| Assistant["AI assistant"]
    App <-->|"Permitted actions<br/>and results"| Project["Project files"]
```

### Tools and access levels

The agent asks for actions with `programming-with-anything-tool` blocks. What runs depends on the access level you pick in the composer:

| Tool | What it does | Full access | Run with approval (default) | Read only |
| --- | --- | :---: | :---: | :---: |
| `read` | Reads files or lists a folder | ✅ | ✅ | ✅ |
| `find` | Searches file names or contents | ✅ | ✅ | ✅ |
| `update_plan` | Shows the agent's step list | ✅ | ✅ | ✅ |
| `inspect_binary` | Inspects local binary headers without running the file | ✅ | ✅ | ✅ |
| `search_binary_strings` | Searches printable ASCII in a local binary | ✅ | ✅ | ✅ |
| `inspect_javascript` | Inspects JavaScript source hints or package metadata | ✅ | ✅ | ✅ |
| `apply_patch` | Creates, edits or deletes files | ✅ | Asks first | ❌ |
| `exec_command` | Runs a shell command in the project | ✅ | Asks first | ❌ |

*Asks first* shows the diff or the command line and waits for **Approve** or **Skip**. In read-only mode the agent is told why an edit or command was refused.

File tools are confined to the project folder (`/workspace`), refuse `..` and `.git`, and validate every patch target before writing.

See the [REA investigation guide](docs/rea.md) for the chat workflow, examples and current limits.

Choose **Tools → REA** next to the chat to select a file in the project, then describe the behavior to investigate. Type `@` and select **@rea** to open the same picker, or enter `@rea` and a project path directly. For supported standalone ELF, PE and thin Mach-O files, the chat shows a partial assembly preview. Supported straight-line x86, x64 and ARM64 blocks ending in a standard return also show register pseudocode. Arithmetic wraps to the operand width. The preview omits flags, stack effects of the return and calling conventions. Select a decoded candidate address to prepare a follow-up inspection with `/addr 0x...`. For standalone ELF, PE and thin Mach-O binaries, the agent can follow a known static virtual address with `inspect_binary` and decimal `code_address` on supported architectures. The mobile file picker browses the project on the computer; it does not upload a file from the phone. When exactly one supported `/workspace/` path is included, the app inspects it in the background first and includes the result in the prompt; quote paths with spaces. Otherwise the agent can request an inspection in the normal copy-and-paste exchange. Basic binary-header inspection based on [REA](https://github.com/morluto/rea), licensed under MIT, and ASCII string and JavaScript inspections inspired by REA. Binary inspection identifies ELF, PE, DOS MZ, WebAssembly, DEX and Android boot signatures; it does not validate entire programs. For iOS IPA files, REA checks up to eight top-level executable candidates in Payload app bundles by streaming one candidate at a time to a temporary file (128 MiB each, 256 MiB total). It prioritizes CFBundleExecutable from binary or XML Info.plist files up to 256 KiB in the first 16 bundles and reports bundle identifiers and versions. Select **Inspect executable** on an IPA card to focus on a declared executable, including one omitted from the eight initial candidates. The generated `/ipa` selection depends on the ZIP directory and executable path. Reinspect the archive if the selection expires. IPA analysis separates extensions in `Payload/*.app/PlugIns/*.appex` from the host app and lists their declared extension points. For declared executables, ZIP labels identify matching archive paths from local Mach-O dependencies and runpaths. They do not confirm runtime loading. The first 16 bundles share the metadata budget, with host apps first. IPA and macOS cards also show declared platforms, background modes and URL schemes. REA keeps up to 16 distinct values per list and previews eight. These declarations do not establish runtime behavior. Signatures are not verified. String search examines up to 16 MiB. JavaScript and TypeScript inspection uses Oxc in Rust to index up to 40 items per page, including declarations, imports and source map comments with line and byte ranges. Files above 256 KiB or beyond structural limits use an approximate text scan up to 1 MiB. Syntax errors are reported. Use **Next batch** to continue an APK search from its first pending DEX, for example `/method save /batch classes17.dex`. Each batch covers at most 16 files. Counts are per batch. Use **More results** to continue the syntax index. Select an indexed class, method or function in chat to request its source excerpt (up to 8 KiB). Pass a returned js_reference as js_symbol to inspect the surrounding source at that use. Pass next_excerpt or previous_excerpt as js_symbol to navigate long declarations without gaps. Selected JavaScript and TypeScript bindings include up to 32 same-file lexical references per page when resolved. Pass next_refs or previous_refs as js_symbol to browse more uses. For package.json, inspect declared entry points and export conditions separately. For package entries and relative imports, local_candidate identifies a possible workspace file for separate inspection. Runtime loading and dynamic property calls remain unresolved. Choose **Open module** in the chat to prepare the next inspection. Ambiguous paths are skipped. If the file changes, inspect it again to refresh the selection. Source files are never executed by the inspector. Limits and truncation are reported in results. Targets must be inside the selected project. REA attribution and license are in `NOTICE` and `docs/licenses/REA-MIT.txt`.

Choose **Dependencies** or use `@rea "/workspace/My Notes.exe" /dependencies` for a focused list of declared libraries by architecture in PE, ELF and Mach-O files. This does not track runtime loading.

For an Android overlay snapshot, save the UTF-8 output of `adb shell cmd overlay list --user current org.example` next to the matching APK as `Notes.apk.overlays`, substituting its package ID. Use `@rea "/workspace/Notes.apk" /overlays`. REA shows enabled overlays in descending priority for that package only. Optionally add local v10 maps under `Notes.apk.overlays.d/<overlay-package>.idmap`. For a named overlay use `package@name.idmap`. REA checks up to eight enabled overlays in priority order and reports up to 64 candidate matches for manifest resource IDs. Each target map must match the XOR of the manifest and resource table CRC32 values, checked separately against the ZIP directory. Optionally place `<overlay-package>.apk` beside its map. REA checks both ZIP CRCs, the combined idmap CRC, package and targetPackage. Failed checks exclude that map. Missing APKs are marked `not_supplied`. For matching APKs, the chat card shows candidate values from the overlay resource table alongside direct mappings. Inline strings appear beside their IDs. These checks do not authenticate signatures. The snapshot may be stale and does not establish which overlay supplies a particular value.

For Android, use `@rea "/workspace/Notes.apk" /locale es-EC` to request Spanish resources for Ecuador. This sets language and region only. Run DEX method searches separately. Cross-region fallback is not inferred.

For a Linux application extracted into the project, select its launcher's `.desktop` file. For example, use `@rea "/workspace/Notes.AppDir/usr/share/applications/notes.desktop"`. REA reads the application name, categories and program name without running the launcher or forwarding its arguments. **Inspect executable** appears when a single local candidate is available. A candidate does not establish which program the system would launch.


The binary inspector reads bounded APK ZIP central-directory entries and Android binary XML manifests, DEX tables, up to 200 class descriptors, 40 method bodies and 128 resolved or unresolved references from decoded instructions, and U-Boot legacy image headers. It compares header and payload CRC32 separately, skipping payloads over 128 MiB. CRC32 does not authenticate firmware. It decodes a small DEX opcode subset and emits register pseudocode only for fully supported methods with straight-line code or labeled branches without exception handlers. Disjoint protected ranges with no jumps and terminating handlers (shared or nested up to four levels) can also yield try/catch pseudocode. DEX calls show the declared method, receiver and argument registers when the prototype matches. The result temporary belongs to the preceding call. The initial APK or DEX report offers up to six methods with code per previewed DEX. Choose **Browse methods** to page through local definitions without a name filter. Search local DEX method names with `inspect_binary` and `dex_method_query` (case-insensitive substring). Choose **Declared call** to follow a unique linked method with code in the initial DEX overview or a same-class definition from a selected method. Use **Open caller** on an overview link to inspect its source. The card lists up to eight distinct edges and shows the first call offset per edge. Selected methods show up to twelve call sites with hexadecimal offsets in DEX code units and method indices local to the source DEX. Static links do not establish dynamic dispatch. Choose **Launcher methods** on an APK card to search by the declared activity class, following aliases to their target. Use `/method class:org.example.MainActivity` for an exact, case-sensitive class search across DEX pages. The result lists locally defined methods and does not establish which ones ran. Append `/method save` or `/metodo guardar` after selecting an APK or DEX in chat. Use **More results** to continue a page or **Search in** to query a pending DEX (up to 16 pending shortcuts per report). Select a matching method with code to fill an empty chat draft, then send it to inspect that method. The shortcut is `/dex 42 classes2.dex` for APKs or `/dex 42` for standalone DEX files. APK searches without `dex_entry` scan up to 16 entries sequentially and stop after a page brings the total to at least 20 matches. Supply `dex_entry` for pending entries or subsequent pages. Each page scans up to 4096 definitions and returns up to 20 matches. Continue with `dex_start` set to `next_dex_start` until it is null. For a focused report beyond the preview, use `inspect_binary` with `dex_method_index` and, for APKs, the exact `dex_entry` such as `classes5.dex`. Code inspection requires a DEX up to 16 MiB. Follow declared_method and declared_callers by DEX filename and method_index. Links require a unique matching class, name, parameters and return type among inspected methods. Dynamic dispatch is not resolved. Quoted string constants and supported single-register field accesses retain their DEX indices in the disassembly. DEX try ranges and typed or catch-all handlers are reported separately. For methods with branches, labeled pseudocode uses ordered protect [start, end) catch directives. The end label is excluded. The inspector can decode up to four embedded DEX files and four native ELF libraries streamed individually to temporary storage (128 MiB each, 256 MiB combined), select resource configurations by MCC, MNC, two-letter language with optional exact two-letter region (no cross-region fallback), grammatical gender, layout direction, screen size and aspect, smallest width dp, width and height dp, round screen, color mode, orientation, UI mode, density, touch, keyboard and navigation visibility and type, pixel dimensions and SDK version using inspect_binary argument resource_config_hex (configuration bytes excluding the size field), follow aliases and merge style parents available in the provided tables. Other nonzero resource qualifiers prevent a selection rather than being guessed. Optional resource_apks supplies up to four framework or split APK paths inside the workspace; later supplied tables take precedence for duplicate values. Dynamic library IDs are inferred by matching library names to unambiguous package IDs in the supplied tables, with optional explicit table-specific resource_package_map overrides. Runtime package assignments are not discovered and may differ from on-disk IDs. Table 0 is the first provided resources.arsc, including the base APK only if present. This implements only a subset of [Android resource matching](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/ResourceTypes.cpp); [RRO idmap and official overlay precedence](https://source.android.com/docs/core/runtime/rros) remain unsupported. The resource reader supports sparse indices, 16-bit offsets and compact scalar entries. CRC checks are limited to the APK manifest and resource table. APK signatures are not verified. ZIP64 and multidisk archives are unsupported. This is not a general decompiler. Android idmap v10 inspection includes direct and reverse mappings, inline values, configurations and local strings. Standalone idmap inspection does not verify APK CRCs, enabled state or overlay priority.

### Architecture

A single native application with no account, telemetry or background service. It checks GitHub for updates; project content stays on your computer unless you paste it somewhere yourself or turn on mobile access.

```mermaid
flowchart LR
    UI["Desktop interface<br/>egui"] --> Exchange["Exchange flow"]
    Exchange --> Prompt["Prompt builder"]
    Exchange --> Tools["Tool runner"]
    Prompt --> Project[("Project files")]
    Tools --> Project
    UI --> Storage[("Local workspace<br/>chats and settings")]
    UI --> Mobile["Mobile server<br/>optional"]
    Mobile <-->|"Encrypted messages"| Phone["Phone browser"]
```

| Part | Module | Role |
| --- | --- | --- |
| Interface | `app.rs`, `widgets.rs`, `theme.rs` | Window, sidebar, chats, composer, files, terminal, settings |
| Exchange | `flow.rs`, `exchange.rs` | Builds each prompt and decides which steps run |
| Tools | `actions.rs`, `terminal.rs` | Runs `read`, `find`, `apply_patch` and `exec_command` inside the project |
| Storage | `history.rs` | Saves projects, chats and settings locally |
| Skills | `skills.rs` | Finds `SKILL.md` skills on the computer and in the project |
| Mobile | `mobile/`, `app/mobile_view.rs` | Optional phone access over a temporary tunnel |

See [ARCHITECTURE.md](ARCHITECTURE.md) for the details.

### Mobile access

**Mobile access** in the top bar opens a temporary Cloudflare tunnel to a small site where your phone works with the same projects and chats. The phone opens in the same language as the desktop app.

No mobile installation is required. Keep the desktop app running and connect from your phone's browser:

1. Select **Mobile access** in the desktop app and choose **Generate mobile link**.
2. Scan the QR code or open the link on your phone, then sign in with the access key shown on the desktop.
3. Select a project and chat. Copy prompts to your AI assistant, paste replies back, and review actions from your phone.
4. Stop mobile access in the desktop app when you are finished. The link and key also stop working when the app closes.

<p align="center">
  <img src="docs/assets/mobile-sign-in.png" alt="Mobile sign-in screen" width="230">
  <img src="docs/assets/mobile-workspace.png" alt="Mobile chat and prompt exchange" width="230">
  <img src="docs/assets/mobile-projects.png" alt="Mobile projects and chat navigation" width="230">
</p>
<p align="center"><sub>Mobile interface shown with a sample project and chat.</sub></p>

```mermaid
flowchart LR
    Phone["Phone browser"] <-->|"HTTPS · encrypted messages"| Tunnel["Cloudflare quick tunnel"]
    Tunnel <-->|"Local connection"| Server["Local server<br/>127.0.0.1"]
    Server <--> App["Desktop application"]
```

| Layer | How it is protected |
| --- | --- |
| Sign-in | One-time key, proved with HMAC over a single-use challenge, so the key never crosses the network |
| Traffic | Every request and reply is end-to-end encrypted with AES-256-GCM; Cloudflare only sees ciphertext |
| Attempts | The site shows the tries left; too many wrong keys lock the sign-in |
| Devices | The desktop lists signed-in phones and can sign each one out |
| Lifetime | Turns off after the idle time you choose (or never), when you stop it, or when the app closes |

### Also included

- A built-in terminal and a file explorer with preview.
- Skills discovered from `~/.agents/skills`, `~/.claude/skills`, `~/.programming-with-anything/skills` and the project's own skill folders.
- Standing instructions, reply language, dark and light themes.
- Import of projects and chats from the earlier Electron version.
- A short launch animation of the wordmark (click or press a key to skip).

Everything is stored locally in `%APPDATA%\Programming-with-anything\native\workspace.json` (or the platform equivalent). The app has no account, telemetry or network service of its own.

## Portable downloads

On Windows x64, run the direct EXE, or extract the ZIP and run the same executable. The app runs without installation or administrator rights. For macOS and Linux, check the release assets for platform packages. On macOS, extract the universal ZIP and open **Programming with anything.app**. On Linux, extract the TAR.GZ for your architecture and run `programming-with-anything` from the extracted folder.

The app checks for newer releases when it starts and periodically while it is open. It downloads a matching portable release, verifies its SHA-256 against GitHub's release metadata, and applies it when you close the app; open it again to use the update. The application folder must be writable. Your projects and chats stay in your user profile. Versions through 0.2.3 do not have the updater and must be replaced manually once. If you are switching from the earlier Electron app, download the portable package manually. The native app can import compatible projects and chats from that version.

An unsigned Windows executable can show “Unknown publisher” or a SmartScreen warning. On macOS, an app without Developer ID notarization may be blocked by Gatekeeper. Verify the downloads against the checksum files on the [release page](https://github.com/Marco260104/Programming-with-anything/releases/latest). See the [Code signing policy](docs/release-signing.md) for publisher verification.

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

On macOS or Linux, run `bash scripts/build-portable-unix.sh` for the corresponding portable package.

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

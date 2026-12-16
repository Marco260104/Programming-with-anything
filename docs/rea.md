# REA in Programming with anything

REA runs local Rust inspection tools against files in the selected project. Open Tools above New chat for the guide, or choose Tools beside the composer and select REA. Typing @ and choosing @rea opens the project file picker.

The mobile client selects files on the connected computer. The computer performs the analysis. Choose a file, review its path, choose a suggested action or write a question, and send. The local report becomes evidence in the prompt copied to your external agent. Paste the agent response back into the harness to continue the tool exchange.

Results put the summary and navigation actions first. Choose an action, then press Send to open it. Expand **Full technical report** to see machine addresses, DEX indices and the original report fields.

## Android investigation

Start with a project APK.

```text
@rea "/workspace/My Notes.apk" Describe the entry points and where notes may be stored.
```

The manifest card identifies declared launcher activities and follows activity aliases. Choose Launcher methods to search the exact destination class. Choose a method to inspect its bytecode and supported register pseudocode. Declared call and Open caller buttons follow links found in inspected definitions. These links do not resolve dynamic dispatch.

Search methods by name or exact class.

```text
@rea "/workspace/My Notes.apk" /method save
@rea "/workspace/My Notes.apk" /method class:org.example.MainActivity
```

More results continues a DEX method page. Next batch continues the APK search across remaining DEX files. Search reports identify errors, pending files and the number of scanned methods. A partial search with no matches does not prove that the requested behavior is absent.

The overview reads up to 40 method bodies, with 64 instructions per body. Selecting a method increases its budget to 1,024 instructions. The report includes decoded code units, the instruction budget and a stop reason. Unsupported instructions and remaining code are reported.

Supported register pseudocode includes integer arithmetic, 64-bit arithmetic, array access, numeric conversions, floating point arithmetic, comparisons, branches and explicit monitor operations. Types are partly represented through bit conversions and register pairs. Pseudocode completeness describes reconstruction of supported instructions. It does not certify runtime correctness, lock balance or source recovery.

## Register pseudocode

A pair such as `wide(v0, v1)` represents one 64-bit value. Floating point operations use `from_bits` and `to_bits` to preserve the distinction between the value and its register representation.

A reference such as `type@7` is an index in the current DEX type table. Instruction references provide the corresponding descriptor when resolution succeeds. Object allocation and constructor calls remain separate operations. A filled array produces an object result that can be captured by the immediately following `move-result-object`.

Wide instance and static field reads and writes preserve the register pair and require a matching `long` or `double` field descriptor. Method cards on desktop and mobile also list bounded field read/write sites with owner, type and bytecode offset. Unresolved references and truncated lists are marked partial.

Typed array helpers retain the original opcode kind. Monitor helpers identify lock operations. A complete pseudocode body indicates that its supported instructions were reconstructed. It does not establish valid object initialization, balanced locks or runtime behavior.

Packed and sparse DEX switches produce labeled case and default destinations. Their tables are reported separately as data payloads. Inspection validates table alignment, the order of inspected sparse keys and the destinations it decodes. It inspects up to 128 cases per table and 512 per method, subject to the shared instruction and payload budget. When cases are omitted, REA keeps the disassembly, flags the switch as partial and reports its total case count. These labels represent control flow rather than recovered Java source.

For a selected method with fully decoded pseudocode, REA can render a single forward conditional, a two-arm conditional with a shared continuation, or a loop with one back edge as structured pseudocode. The report also retains the labeled version and original code-unit offsets. This rendering covers simple regions without switch tables or exception handlers.

Selected methods also report declared incoming register types when the prototype agrees with the code header. The layout accounts for the receiver, wide values and array references. These types describe method entry.

## Android resources on a connected device

Run an explicit lookup for one resource when the target package is installed. The computer running REA needs `adb` on `PATH` and an authorized device or emulator. Find the device serial with `adb devices -l` and select an Android user ID.

```text
@rea "/workspace/My Notes.apk" /android-lookup emulator-5554 0 string/app_name
```

REA reads the manifest package name and asks Android to resolve the named resource using that user's current device configuration and enabled overlays. The result is the device command's output. App-specific configuration overrides, installed APK identity and runtime resource IDs remain unverified. For offline inspection, `/overlays` continues to correlate a recorded overlay list with local APK and idmap evidence.

## Native applications

Choose Dependencies for PE, ELF and Mach-O files.

```text
@rea "/workspace/My Notes.exe" /dependencies
```

This reads declared standard imports or library commands. It skips symbol and code analysis. Runtime library loading remains unverified.

On Windows, select a project executable that is already running and provide its PID to capture the loader's module inventory.

```text
@rea "/workspace/My Notes.exe" /runtime 1234
```

The host checks that the PID's executable path matches the selected file. The snapshot contains up to 256 module names and mapped image sizes. Data-file loads, execution paths and indirect-call destinations are outside the snapshot's coverage.

For Linux, start from a project .desktop launcher. For macOS, select the app folder or Contents/Info.plist and follow Inspect executable. For iPhone, select an IPA and choose a declared app or extension executable. IPA selections expire when its ZIP directory changes.

ARM64 register pseudocode includes multiply-add, multiply-subtract and signed and unsigned division when a supported block ends in a return.

## JavaScript and firmware

JavaScript and TypeScript declaration reports distinguish calls, constructor use, writes and read-modify-write references within lexical scope.

Android boot headers v0–v4 and vendor boot headers v3–v4 report page sizes and declared section offsets and lengths. REA checks the ranges against the file size. Payloads and signatures remain unverified.

## Reading reports

The desktop and mobile clients provide pages for long reports. Desktop also offers Copy full report. Cards contain previews and bounded navigation choices. The full report remains available through the report pages and the external-agent prompt.

Archive members are inspected sequentially using temporary storage and explicit size budgets. Memory use depends on the input and report size. Rust implementation does not imply zero RAM use.

## Attribution and remaining scope

The implementation adapts parts of REA by morluto under the MIT license. See [NOTICE](../NOTICE) and the [REA license](licenses/REA-MIT.txt) for the adapted source revision and attribution.

This is an ongoing Rust implementation. General source recovery, broader native decompilation, call and execution-path tracing, automatic runtime resource-ID mapping and complete parity with the original REA are unfinished. Automated tests cover generated fixtures, real Windows binaries and the shared desktop/mobile paths. Physical-device validation remains pending.

Archive benchmarks can be run as isolated tests. Set `REA_SAMPLE_APK` to an APK with DEX and an ELF library, or `REA_SAMPLE_IPA` to an IPA with a declared Mach-O executable. Run `cargo test --locked benchmark_apk_streaming -- --ignored` or `cargo test --locked benchmark_ipa_streaming -- --ignored`, respectively. To record peak resident memory, measure the resulting test executable directly with the same filter and `--ignored`, excluding Cargo's build process.

One Windows run recorded the following process peak working sets. The original REA 7.0.0 used `inspect-artifact --json --no-retain` with Node.js 24.22.1. The Rust test executable used bounded format-specific reports. REA 7.0.0 additionally inventoried archive entries and produced separate evidence summaries, so the values describe the respective workflows.

| Sample | Rust test process | REA 7.0.0 Node process |
| --- | ---: | ---: |
| [VLC 3.6.5 ARM64 APK](https://download.videolan.org/videolan/vlc-android/3.6.5/), 45.11 MiB | 24.25 MiB | 412.60 MiB |
| [UTM 4.7.5 IPA](https://github.com/utmapp/UTM/releases/tag/v4.7.5), 124.03 MiB | 10.04 MiB | 362.00 MiB |
| `libvlc.so` from the APK | 7.31 MiB | 332.24 MiB |
| Windows test executable | 10.20 MiB | 331.53 MiB |
| Windows `kernel32.dll` | 11.41 MiB | 265.21 MiB |

## Desktop inspection reference

Choose **Tools → REA** next to the chat to select a file in the project, then describe the behavior to investigate. Type `@` and select **@rea** to open the same picker, or enter `@rea` and a project path directly. For supported standalone ELF, PE and thin Mach-O files, the chat shows a partial assembly preview. Supported straight-line x86, x64 and ARM64 blocks ending in a standard return also show register pseudocode. Arithmetic wraps to the operand width. The preview omits flags, stack effects of the return and calling conventions. Select a decoded candidate address to prepare a follow-up inspection with `/addr 0x...`. For standalone ELF, PE and thin Mach-O binaries, the agent can follow a known static virtual address with `inspect_binary` and decimal `code_address` on supported architectures. The mobile file picker browses the project on the computer; it does not upload a file from the phone. When exactly one supported `/workspace/` path is included, the app inspects it in the background first and includes the result in the prompt; quote paths with spaces. Otherwise the agent can request an inspection in the normal copy-and-paste exchange. Basic binary-header inspection based on [REA](https://github.com/morluto/rea), licensed under MIT, and ASCII string and JavaScript inspections inspired by REA. Binary inspection identifies ELF, PE, DOS MZ, WebAssembly, DEX and Android boot signatures; it does not validate entire programs. For iOS IPA files, REA checks up to eight top-level executable candidates in Payload app bundles by streaming one candidate at a time to a temporary file (128 MiB each, 256 MiB total). It prioritizes CFBundleExecutable from binary or XML Info.plist files up to 256 KiB in the first 16 bundles and reports bundle identifiers and versions. Select **Inspect executable** on an IPA card to focus on a declared executable, including one omitted from the eight initial candidates. The generated `/ipa` selection depends on the ZIP directory and executable path. Reinspect the archive if the selection expires. IPA analysis separates extensions in `Payload/*.app/PlugIns/*.appex` from the host app and lists their declared extension points. For declared executables, ZIP labels identify matching archive paths from local Mach-O dependencies and runpaths. They do not confirm runtime loading. The first 16 bundles share the metadata budget, with host apps first. IPA and macOS cards also show declared platforms, background modes and URL schemes. REA keeps up to 16 distinct values per list and previews eight. These declarations do not establish runtime behavior. Signatures are not verified. String search examines up to 16 MiB. JavaScript and TypeScript inspection uses Oxc in Rust to index up to 40 items per page, including declarations, imports and source map comments with line and byte ranges. Files above 256 KiB or beyond structural limits use an approximate text scan up to 1 MiB. Syntax errors are reported. Use **Next batch** to continue an APK search from its first pending DEX, for example `/method save /batch classes17.dex`. Each batch covers at most 16 files. Counts are per batch. Use **More results** to continue the syntax index. Select an indexed class, method or function in chat to request its source excerpt (up to 8 KiB). Pass a returned js_reference as js_symbol to inspect the surrounding source at that use. Pass next_excerpt or previous_excerpt as js_symbol to navigate long declarations without gaps. Selected JavaScript and TypeScript bindings include up to 32 same-file lexical references per page when resolved. Pass next_refs or previous_refs as js_symbol to browse more uses. For package.json, inspect declared entry points and export conditions separately. For package entries and relative imports, local_candidate identifies a possible workspace file for separate inspection. Runtime loading and dynamic property calls remain unresolved. Choose **Open module** in the chat to prepare the next inspection. Ambiguous paths are skipped. If the file changes, inspect it again to refresh the selection. Source files are never executed by the inspector. Limits and truncation are reported in results. Targets must be inside the selected project. REA attribution and license are in `NOTICE` and `docs/licenses/REA-MIT.txt`.

Choose **Dependencies** or use `@rea "/workspace/My Notes.exe" /dependencies` for a focused list of declared libraries by architecture in PE, ELF and Mach-O files. This does not track runtime loading.

For an Android overlay snapshot, save the UTF-8 output of `adb shell cmd overlay list --user current org.example` next to the matching APK as `Notes.apk.overlays`, substituting its package ID. Use `@rea "/workspace/Notes.apk" /overlays`. REA shows enabled overlays in descending priority for that package only. Optionally add local v10 maps under `Notes.apk.overlays.d/<overlay-package>.idmap`. For a named overlay use `package@name.idmap`. REA checks up to eight enabled overlays in priority order and reports up to 64 candidate matches for manifest resource IDs. Each target map must match the XOR of the manifest and resource table CRC32 values, checked separately against the ZIP directory. Optionally place `<overlay-package>.apk` beside its map. REA checks both ZIP CRCs, the combined idmap CRC, package and targetPackage. Failed checks exclude that map. Missing APKs are marked `not_supplied`. For matching APKs, the chat card shows candidate values from the overlay resource table alongside direct mappings. Inline strings appear beside their IDs. These checks do not authenticate signatures. The snapshot may be stale and does not establish which overlay supplies a particular value.

For Android, use `@rea "/workspace/Notes.apk" /locale es-EC` to request Spanish resources for Ecuador. This sets language and region only. Run DEX method searches separately. Cross-region fallback is not inferred.

For a Linux application extracted into the project, select its launcher's `.desktop` file. For example, use `@rea "/workspace/Notes.AppDir/usr/share/applications/notes.desktop"`. REA reads the application name, categories and program name without running the launcher or forwarding its arguments. **Inspect executable** appears when a single local candidate is available. A candidate does not establish which program the system would launch.


The binary inspector reads bounded APK ZIP central-directory entries and Android binary XML manifests, DEX tables, up to 200 class descriptors, 40 method bodies and 128 resolved or unresolved references from decoded instructions, and U-Boot legacy image headers. It compares header and payload CRC32 separately, skipping payloads over 128 MiB. CRC32 does not authenticate firmware. It decodes a small DEX opcode subset and emits register pseudocode only for fully supported methods with straight-line code or labeled branches without exception handlers. Disjoint protected ranges with no jumps and terminating handlers (shared or nested up to four levels) can also yield try/catch pseudocode. DEX calls show the declared method, receiver and argument registers when the prototype matches. The result temporary belongs to the preceding call. The initial APK or DEX report offers up to six methods with code per previewed DEX. Choose **Browse methods** to page through local definitions without a name filter. Search local DEX method names with `inspect_binary` and `dex_method_query` (case-insensitive substring). Choose **Declared call** to follow a unique linked method with code in the initial DEX overview or a same-class definition from a selected method. Use **Open caller** on an overview link to inspect its source. The card lists up to eight distinct edges and shows the first call offset per edge. Selected methods show up to twelve call sites with hexadecimal offsets in DEX code units and method indices local to the source DEX. Static links do not establish dynamic dispatch. Choose **Launcher methods** on an APK card to search by the declared activity class, following aliases to their target. Use `/method class:org.example.MainActivity` for an exact, case-sensitive class search across DEX pages. The result lists locally defined methods and does not establish which ones ran. Append `/method save` or `/metodo guardar` after selecting an APK or DEX in chat. Use **More results** to continue a page or **Search in** to query a pending DEX (up to 16 pending shortcuts per report). Select a matching method with code to fill an empty chat draft, then send it to inspect that method. The shortcut is `/dex 42 classes2.dex` for APKs or `/dex 42` for standalone DEX files. APK searches without `dex_entry` scan up to 16 entries sequentially and stop after a page brings the total to at least 20 matches. Supply `dex_entry` for pending entries or subsequent pages. Each page scans up to 4096 definitions and returns up to 20 matches. Continue with `dex_start` set to `next_dex_start` until it is null. For a focused report beyond the preview, use `inspect_binary` with `dex_method_index` and, for APKs, the exact `dex_entry` such as `classes5.dex`. Code inspection requires a DEX up to 16 MiB. Follow declared_method and declared_callers by DEX filename and method_index. Links require a unique matching class, name, parameters and return type among inspected methods. Dynamic dispatch is not resolved. Quoted string constants and supported single-register field accesses retain their DEX indices in the disassembly. DEX try ranges and typed or catch-all handlers are reported separately. For methods with branches, labeled pseudocode uses ordered protect [start, end) catch directives. The end label is excluded. The inspector can decode up to four embedded DEX files and four native ELF libraries streamed individually to temporary storage (128 MiB each, 256 MiB combined), select resource configurations by MCC, MNC, two-letter language with optional exact two-letter region (no cross-region fallback), grammatical gender, layout direction, screen size and aspect, smallest width dp, width and height dp, round screen, color mode, orientation, UI mode, density, touch, keyboard and navigation visibility and type, pixel dimensions and SDK version using inspect_binary argument resource_config_hex (configuration bytes excluding the size field), follow aliases and merge style parents available in the provided tables. Other nonzero resource qualifiers prevent a selection rather than being guessed. Optional resource_apks supplies up to four framework or split APK paths inside the workspace; later supplied tables take precedence for duplicate values. Dynamic library IDs are inferred by matching library names to unambiguous package IDs in the supplied tables, with optional explicit table-specific resource_package_map overrides. Runtime package assignments are not discovered and may differ from on-disk IDs. Table 0 is the first provided resources.arsc, including the base APK only if present. This implements only a subset of [Android resource matching](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/ResourceTypes.cpp); [RRO idmap and official overlay precedence](https://source.android.com/docs/core/runtime/rros) remain unsupported. The resource reader supports sparse indices, 16-bit offsets and compact scalar entries. CRC checks are limited to the APK manifest and resource table. APK signatures are not verified. ZIP64 and multidisk archives are unsupported. This is not a general decompiler. Android idmap v10 inspection includes direct and reverse mappings, inline values, configurations and local strings. Standalone idmap inspection does not verify APK CRCs, enabled state or overlay priority.

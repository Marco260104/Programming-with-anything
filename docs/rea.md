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

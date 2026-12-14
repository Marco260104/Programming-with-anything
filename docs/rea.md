# REA in Programming with anything

REA runs local Rust inspection tools against files in the selected project. Open Tools above New chat for the guide, or choose Tools beside the composer and select REA. Typing @ and choosing @rea opens the project file picker.

The mobile client selects files on the connected computer. The computer performs the analysis. Choose a file, review its path, choose a suggested action or write a question, and send. The local report becomes evidence in the prompt copied to your external agent. Paste the agent response back into the harness to continue the tool exchange.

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

## Native applications

Choose Dependencies for PE, ELF and Mach-O files.

```text
@rea "/workspace/My Notes.exe" /dependencies
```

This reads declared standard imports or library commands. It skips symbol and code analysis. Runtime library loading remains unverified.

For Linux, start from a project .desktop launcher. For macOS, select the app folder or Contents/Info.plist and follow Inspect executable. For iPhone, select an IPA and choose a declared app or extension executable. IPA selections expire when its ZIP directory changes.

## Reading reports

The desktop and mobile clients provide pages for long reports. Desktop also offers Copy full report. Cards contain previews and bounded navigation choices. The full report remains available through the report pages and the external-agent prompt.

Archive members are inspected sequentially using temporary storage and explicit size budgets. Memory use depends on the input and report size. Rust implementation does not imply zero RAM use.

## Attribution and remaining scope

The implementation adapts parts of REA by morluto under the MIT license. See [NOTICE](../NOTICE) and the [REA license](licenses/REA-MIT.txt) for the adapted source revision and attribution.

This is an ongoing Rust implementation. General source recovery, complete native decompilation, runtime tracing and complete parity with the original REA are unfinished. Automated tests cover generated fixtures, local Windows binaries and the shared desktop/mobile flows. Physical-device validation remains pending.

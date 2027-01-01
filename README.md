# VBA Builder

<img src="assets/icons/focus-128.png" alt="VBA Builder Focus logo" width="96">

An open-source Rust toolkit for inspecting, extracting and eventually rebuilding VBA projects independently of their host application.

**Development status: 0.9.25-alpha.1 workspace version; project-first IDE modernization targeting 0.9.26-alpha.1. Experimental VBA inspection, extraction, rebuilding and form editing; not a VBA compiler.**

## IDE modernization

The project-first workspace provides component navigation, tabbed source editing, optional AI assistance and integrated experimental UserForm editing. See the [IDE roadmap](docs/IDE_ROADMAP.md) and [unreleased changes](CHANGELOG.md) for scope and validation status. SOLIDWORKS is the primary target; Excel, Word and AutoCAD are secondary roadmap targets. PowerPoint and Access are deferred for further development; existing format capabilities are retained.

## Current scope

- Optional experimental [AI assistant](docs/AI.md) in the Focus workspace: GPT/ChatGPT via OpenAI API, Gemini, Claude, DeepSeek and other cloud/local providers, explicit context preview, on-demand model discovery, optional versioned SOLIDWORKS API reference context and reviewed code drafts. No automatic network requests or macro execution.

- Read-only Win64 type-library registry audit, local native-host fixture generator and fingerprint-checked acceptance report templates. See [native test guide](docs/HOST_TEST.md).

- Experimental template-free SWP generation, existing XLSM/DOCM/PPTM package inspection, extraction and module source replacement, explicit reference editing/copy, batch creation/validation and native Rust Focus GUI plus optional classic Win32 and Tk previews. See [workflows](docs/WORKFLOWS.md) and [host compatibility matrix](docs/COMPATIBILITY.md).

- Create a raw VBA CFB from a TOML manifest and multiple BAS/CLS files, without an existing macro; optional explicitly declared registered type-library references. See [creation guide](docs/CREATE.md).

- Standalone OLE/CFB containers: structurally detectable VBA projects, including SOLIDWORKS SWP and raw vbaProject.bin.
- Parse MS-OVBA directory metadata and declared source offsets.
- Extract multiple standard modules, class, document and UserForm code as UTF-8.
- Decode Windows-1251 and other supported code pages without lossy replacement.
- Inspect and validate readable binary structure, without executing any VBA.
- Never overwrite the original file or an existing export directory.
- Rebuild an existing CFB project from exported code or replace one module.
- Add, rename or remove writable standard modules and ordinary classes in an existing template; update dir, PROJECT and PROJECTwm together.
- Export a manifest-driven source tree, including conventional .cls files for ordinary classes.
- Export, add and replace ordinary classes using UTF-8 or the original project code page.
- Export and verify raw UserForm designer snapshots, including nested storages, stream payloads and hashes.
- Experimental VBE-style FRM/FRX pair export, code extraction, and same-topology existing-form replacement; native acceptance pending.
- Add a new UserForm directly from a supported adjacent FRM/FRX pair when the target already references Microsoft Forms and the code page matches.
- Import an existing writable UserForm and all designer resources from a compatible donor using `add-form`.
- Remove an existing writable UserForm and its verified designer subtree with `remove-form`.
- Encode MS-OVBA data, invalidate version-dependent caches and verify output by reading it back.
- Preserve all other streams, including designer data, byte-for-byte; refuse protected projects and unrecognized signature streams.

The legacy flat extract command exports class, document and form code only. Manifest exports use conventional class envelopes where supported; forms and documents remain **code-only**, without importable designer definitions or FRX resources. Editable designer resources, automatic host reference resolution, control-reference synthesis without a compatible donor, structural Office document edits, renaming designer modules, and COM validation are not available in this alpha. A serialized SWP is not a host-validated macro. Synthetic fixtures are not usable host macros.

## Build

Install stable Rust (1.85+ is the edition baseline; dependencies may require newer versions).

```sh
cargo build --release
cargo test --workspace
cargo run -p vba-builder -- --help
```

## Usage

Recommended project workflow:

```sh
vba-builder export-project example.swp project
# Edit code in the project directory. Keep the exact original template.
vba-builder build-project example.swp project rebuilt.swp
```

See [project layout and class files](docs/PROJECT.md). Legacy flat workflow:

```sh
vba-builder inspect example.swp
vba-builder validate example.swp
vba-builder extract example.swp exported
# Edit existing UTF-8 code, retain module names and attributes.
vba-builder build example.swp exported rebuilt.swp
# Or replace a single existing module:
vba-builder replace example.swp Main exported/0001_Main.bas patched.swp
# Explicit standard-module operations (always new outputs):
vba-builder add-module example.swp Utilities Utilities.bas added.swp
vba-builder rename-module added.swp Utilities Helpers renamed.swp
vba-builder remove-module renamed.swp Helpers removed.swp
# Remove an existing UserForm and its resources:
vba-builder remove-form example.swp Dialog no-dialog.swp
# Import a compatible existing form (same name and references):
vba-builder add-form no-dialog.swp example.swp Dialog with-dialog.swp
# Direct insertion from native-style files (example code page 1251):
vba-builder add-vbe-form no-dialog.swp Dialog.frm Dialog.frx 1251 from-pair.swp
```

For a full template-bound project export, including all supported UserForms, use
`export-project-full Original.swp FullProject`. It includes adjacent native-style
FRM/FRX pairs, BAS/CLS sources and a v2 manifest. Use the same `build-project`
command for either export format. FRM uses the original code page; BAS/CLS use
UTF-8. See [manifest format](docs/PROJECT.md).

Start the adjacent `vba-builder-gui` (`.exe` on Windows) for the native Rust/egui Focus preview on Windows, Linux and macOS. On Windows x64, `--classic` retains the previous Win32 preview. See [Focus guide](docs/FOCUS.md). The GUI exposes all 46 CLI verbs (49 operation variants), English/Russian labels, native path pickers and resizable DPI-aware layout; it runs the CLI without a shell and requires no Python. See [workflows](docs/WORKFLOWS.md). The export path and rebuilt output must not exist. Keep the template and all exported source files. The build command does not infer module identity changes from filenames; use the dedicated structural commands and re-extract after changing the module set. Source files carry numeric prefixes for collision-safe filenames; their internal VBA names are unchanged. The builder converts UTF-8 back into the original project code page without lossy replacement. UTF-8 text may require conversion before manual import into legacy VBE. Validation checks readability, not VBA syntax, runtime behavior, digital signatures, or host compatibility.

For limitations, cache handling, and a manual SOLIDWORKS test procedure, see [template rebuilding](docs/REBUILD.md).

For structural edits, see [module and class management](docs/STRUCTURE.md). Rename/remove do not update call sites in other modules; review source references before host testing.

See [UserForm designer snapshots](docs/FORMS.md), [roadmap](docs/ROADMAP.md), [format notes](docs/FORMAT.md), [security](SECURITY.md), [Russian overview](docs/README.ru.md).

License: MIT.

Windows x64: use `plan-reference-paths` and `apply-reference-paths` for explicitly reviewed exact registered reference path migration. See [workflows](docs/WORKFLOWS.md). This is not COM binding or native compilation.

The `diagnose`, `compare-projects` and `verify-build` commands provide local structural fingerprints and logical repeatability checks. No report contains source text or registered library paths, but internal names and hashes are private. Archive repeatability is checked for identical payloads; independent executable bit reproducibility is not proven.

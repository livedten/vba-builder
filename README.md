# VBA Builder

An open-source Rust toolkit for inspecting, extracting and eventually rebuilding VBA projects independently of their host application.

**Status: 0.1.0-alpha.1 — experimental read-only core, not a VBA compiler.**

## Current scope

- Standalone OLE/CFB containers: structurally detectable VBA projects, including SOLIDWORKS SWP and raw vbaProject.bin.
- Parse MS-OVBA directory metadata and declared source offsets.
- Extract multiple standard modules, class, document and UserForm code as UTF-8.
- Decode Windows-1251 and other supported code pages without lossy replacement.
- Inspect and validate readable binary structure, without executing any VBA.
- Never overwrite the original file or an existing export directory.

Class, document and form files are **code-only** exports; they do not contain importable designer definitions or FRX resources. ZIP-based Office documents, editable forms, actual SWP generation, COM validation and GUI are not available in this alpha. Synthetic fixtures are not usable host macros.

## Build

Install stable Rust (1.85+ is the edition baseline; dependencies may require newer versions).

```sh
cargo build --release
cargo test --workspace
cargo run -p vba-builder -- --help
```

## Usage

```sh
vba-builder inspect example.swp
vba-builder validate example.swp
vba-builder extract example.swp exported
```

On Windows use `target/release/vba-builder.exe` after compilation. The export path must not exist. Source files carry numeric prefixes for collision-safe filenames; their internal VBA names are unchanged. UTF-8 text may require conversion before importing into legacy VBE. Validation checks readability, not VBA syntax, runtime behavior, digital signatures, or host compatibility.

See [roadmap](docs/ROADMAP.md), [format notes](docs/FORMAT.md), [security](SECURITY.md), [Russian overview](docs/README.ru.md).

License: MIT.

# VBA Builder engineering rules

- Rust 2024, safe Rust in core and CLI; use Result for fallible operations.
- Prefer documented MS-CFB/MS-OVBA/MS-OFORMS structures. Never guess module offsets.
- Do not execute macros when parsing, extracting, or validating.
- Preserve the original file; create new outputs without overwriting existing files.
- Keep host-specific functionality isolated from common formats.
- Reject unsupported encodings and malformed lengths; use limits on file and stream sizes.
- Public tests must be original synthetic fixtures. Never commit user projects, templates, binaries, data, personal paths or private repository history.
- Do not claim host compatibility until tested in the actual host.
- Add regression tests for each change. Run cargo fmt, cargo test, cargo clippy, and release build.
- Maintain CHANGELOG.md and docs/ROADMAP.md.

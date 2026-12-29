# Changelog

## 0.2.0-alpha.1 — 2026-12-29

- Add lossless MS-OVBA compression and template-based build/replace commands.
- Clear version-dependent caches and patch MODULEOFFSET records.
- Preserve non-code streams and verify all source text after serialization.
- Reject protected projects, unrecognized signatures, encoding loss, renamed modules and existing output files.
- Add multi-component rebuild, resource preservation and compression regression tests.
- Native SOLIDWORKS acceptance and VBA compilation are pending.

## 0.1.0-alpha.1 — 2026-12-29

- Initial Rust workspace (core and CLI).
- CFB discovery, MS-OVBA decompression and directory metadata parser.
- Read-only inspection, validation and UTF-8 source export.
- Synthetic multi-module tests, encoding and malformed-input tests.
- Cross-platform CI configuration. Host-level compatibility and SWP writing remain unverified.

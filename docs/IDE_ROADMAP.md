# VBA Builder IDE modernization

Target: 0.9.26-alpha.1 and subsequent 0.9.x releases. Preserve existing CLI, Rust core, egui and published releases.

## Host scope
- Primary: SOLIDWORKS SWP, VBA7 x64, early and late binding.
- Secondary: Excel XLSM/XLAM, Word DOCM/DOTM, AutoCAD DVB (planned; support must be verified per format).
- Universal source: BAS, CLS, FRM, FRX.
- Deferred: PowerPoint and Access. Do not remove existing compatibility solely because a host is deferred.

## Workstreams
- Project-first IDE: open/create, component tree, references, tabs, search, properties, draft status, session recovery.
- Editor: syntax highlighting, folding, symbol navigation, completion, diagnostics and formatting.
- UserForms: FRM/FRX fidelity, nested controls, properties, events, grid, alignment, undo and resource preservation.
- SWP: original preservation, export/rebuild comparisons, unchanged stream verification, explicit unsupported cases.
- AI: project context, reviewed multi-file changes, optional providers and local models.
- UI: SVG icons, adjustable panels, themes and keyboard accessibility.
- Git: diff, history and optional repository operations.

## Acceptance gates
- cargo fmt --all -- --check
- cargo test --workspace --locked
- cargo clippy --workspace --all-targets --locked -- -D warnings
- cargo build --workspace --release --locked
- GUI smoke tests and packaging on supported platforms.
- Round-trip fixtures: compare modules, references, form resources and unchanged streams.
- Native SOLIDWORKS/VBE validation is separate from automated tests; never claim it without evidence.
- No release until version metadata and changelog agree and required CI passes.

This is a roadmap, not a claim that every feature is implemented.

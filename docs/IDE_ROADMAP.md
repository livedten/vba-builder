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


## Consolidated roadmap to 1.0

This checklist tracks acceptance, not merely the presence of UI controls. Existing partial implementations must be audited before being extended. Version 0.9.28-alpha.1 is a proposed next milestone, not a published release.

### P0 — Core and designer fidelity
- [ ] Verify SWP inspect/export/rebuild, BAS/CLS/FRM/FRX and unchanged OLE streams with round-trip fixtures.
- [ ] Designer resize handles, multi-selection, copy/paste and duplication with resource preservation.
- [ ] Alignment, distribution, Z-order, TabIndex, grid, zoom and designer undo/redo.
- [ ] Complete standard MSForms toolbox and property/event inspector; keep unsupported native resources read-only.
- [ ] Nested Frame/MultiPage editing with verified storage identities and fail-closed serialization.
- [ ] Compare native form rendering against real host fixtures; distinguish approximate previews from native fidelity.

### P1 — Professional IDE
- [ ] Audit project explorer, automatic form discovery, tabs, session recovery and layout persistence.
- [ ] Syntax highlighting, folding, completion, signature help, symbol navigation, search, formatting and safe refactoring.
- [ ] Command palette, configurable shortcuts, consistent SVG icons, themes and DPI-aware panels.
- [ ] Problems/Output with source navigation and actionable diagnostics.
- [ ] Git status, diff, history, staging, commits, branches and explicit remote operations.
- [ ] Audit References, early/late binding and AI provider integrations; review multi-file changes before applying.

### P2 — Host integration
- [ ] SOLIDWORKS API/Object Browser, versioned constants, templates and VBA7 x64 checks.
- [ ] Investigate supported native debugging interfaces before implementing execution controls; breakpoints, stepping, watches, locals and call stack require real runtime evidence.
- [ ] Verify secondary Excel, Word and AutoCAD workflows; preserve existing PowerPoint/Access capabilities without expanding their priority.

### Release gates — 1.0
- [ ] Regression fixtures for code pages, nested forms, references, protected projects and resource preservation.
- [ ] Windows/Linux/macOS CI, GUI smoke tests, packaging and version/changelog consistency.
- [ ] Native SOLIDWORKS and applicable Office acceptance, visual/DPI checks, documented limitations and user guide.
- [ ] Release candidate with recorded evidence; stable release only after applicable gates pass.

Track each item as planned, partial, implemented, CI-verified or host-verified in subsequent changelog entries. Never overwrite original macros or published releases. Do not equate synthetic fixtures, structural validation or debugger UI with native VBA execution.

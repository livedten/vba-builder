# Changelog

## Unreleased

- Contextual UserForm canvas menus and focused Ctrl/Cmd+C, V and D commands for canonical leaf copy, paste and duplication on root and generated Frame/MultiPage surfaces. Native clipboard text is never imported. Pending geometry has a separate in-memory apply action; shortcuts are disabled while drafts or structural work are pending.

- Application-local UserForm clipboard: copy canonical streamed leaf controls between root surfaces and verified generated Frame/MultiPage pages. Paste assigns destination IDs, names and TabIndex, retains object bytes, and never copies VBA source or writes the clipboard to disk. Unsupported sites, parent controls and oversized objects are rejected.

- On-canvas bottom-right resize handles for supported root controls and generated Frame/MultiPage leaf controls, with grid snapping and bounded sizes. Root geometry history includes resize; nested geometry remains staged.
- Duplicate supported canonical streamed leaf controls at root or inside generated containers; preserve object bytes, assign unique names and IDs, retain source VBA unchanged (event handlers are not copied). Unsupported site metadata and parent copies are rejected.
- Dedicated TabIndex order panels for verified root controls and generated Frame/MultiPage surfaces; reorder Site fields without changing the object stream, TabStop or VBA code.

- Local IDE layout preferences now preserve explorer width/visibility, properties and AI panes, output/problems panels, and separate workspace/standalone designer inspector width, zoom, grid and snapping. Reset and explicit save actions are available; normal exit saves too. Old settings use defaults, and values are bounded. No source or project path is added by the layout schema.

- Direct click selection of generated Frame/MultiPage children and MultiPage design tabs; drag selected editable leaf controls in container-local coordinates with optional grid snapping and visible pending geometry, text and appearance. Pending edits block navigation to another child/page until applied or reset. Native containers remain read-only.
- Extended the form event catalog with explicit QueryClose, indexed MultiPage/TabStrip Click, TextBox KeyPress and BeforeUpdate signatures, and selected additional parameterless events.

- Contextual UserForm event procedure selector for the form, selected root control or selected nested child. Only documented parameterless MSForms handlers are generated; duplicates and oversized drafts are rejected. No VBA execution or compilation is implied.

- Generated Frame and MultiPage pages now support staged leaf control insertion, removal, geometry, supported Caption/Value, colors, font, ListWidth and TabIndex editing. Nested TabStrip shows persisted labels and selected child highlights on the canvas. The inspector selects the design page independently of runtime state. Root-wide IDs and names are verified; nested resource edits carry through FRM/FRX and SWP staging without overwriting the source. Arbitrary native subtrees and parent deletion remain read-only pending verification.

- Shared DPI-scaled outline icons for the Focus IDE activity rail, toolbar, project components, editor tabs and Problems/Output.
- Compact UserForm Toolbox with Pointer and all 15 pictured control icons. Insertion supports fourteen built-in root control types, including experimental empty Frame/MultiPage containers. Unsupported controls are disabled with explanatory tooltips. RefEdit is Excel-specific. Escape cancels placement.
- Added ListBox, OptionButton and ToggleButton insertion with documented MorphData DisplayStyle, size and default flags; caption editing for OptionButton/ToggleButton; full FRM/FRX reopen regression test. Improved approximate checkbox/radio/toggle/list previews and replaced ComboBox glyph with a vector chevron.
- Added default Image, SpinButton and ScrollBar insertion and geometry edits, without picture/value or appearance editing. Reject non-default non-text object layouts; add exact-record and FRM/FRX reopen tests.
- Added TabStrip insertion with two persisted tabs, actual tab-label preview, and FRM/FRX reopen tests. Corrected DisplayedSize/LogicalSize mask for newly generated UserForms.
- Added bounded read-only native Frame/MultiPage surface and child preview (verified CFB storage IDs and CLSIDs; page order from x stream). Added constrained insertion of empty Frame and two-page MultiPage subtrees, with exact entry/CLSID/stream verification and staged project save. Arbitrary native nested resources and parent deletion remain read-only.
- Added synthetic icon rendering and toolbox coverage tests; native visual and host verification pending.

## 0.9.27-alpha.1 (test prerelease)

- Compact file/project menus and separate file, management and search windows.
- Activity rail with provisional glyph icons, collapsible explorer and draggable width.
- Expanded editor area. Full designer integration and visual acceptance remain pending.
- Windows IDE validation passed on 546f342; final version CI pending.

## 0.9.26-alpha.1 (release candidate, publication pending)

- Project-first workspace with automatic opening from the file picker, project creation entry point, component tree, references, context actions and double-click form designer access.
- Side-by-side source editor, optional AI sidebar, component properties, independent component-name filter, tab navigation and bulk tab closing while retaining drafts in memory.
- Project-wide draft and staged-change indicators, source metrics, copy code action and save-as SWP workflow with existing-file protection.
- Single active background workspace worker; preserve existing CLI and Rust/egui architecture.
- IDE modernization roadmap and Windows validation workflow. PowerPoint and Access are deferred roadmap targets, not removed compatibility.
- Source revision 5901dc36 passed CI on Windows, Linux and macOS, including release builds and applicable GUI smoke tests (run 53126834484). Version-bumped build and native host acceptance remain pending. No new release published.

## 0.9.25-alpha.1

- Local development tools: bounded lexical scan of current drafts for missing Option Explicit, possible unresolved assignment/call targets and external constants; inventory of dotted members and a deliberately small, documented SOLIDWORKS obsolete-member advisory catalog with official source links. No type resolution, automatic replacement, host execution or claim of compilation.
- Named host/binding/year profiles and reusable user-editable AI instructions with explicit local TOML load/create-new save and opt-in inclusion in the exact consent-gated AI request preview; no API keys stored by this library. Selected-module baseline line diff and AI proposal diff with a bounded large-input fallback.
- Synthetic tests for analysis, library validation and diff. Native host and visual testing remain required.

## 0.9.24-alpha.1

- Focus UI: viewport-sized operation menus with filter-specific popup state and visible result counts; consistent control contrast and readable navigation without missing glyphs. Identify the operation that produced the last log, preserve it when navigating, and distinguish read-only commands from new-output commands.
- Form designer: move the preview ahead of advanced geometry and save controls, add fit and 100% zoom, adapt canvas scrolling to viewport size, and identify captionless buttons without pretending to render their binary pictures. No VBA execution or change to the format writer; native MSForms fidelity and host acceptance remain pending.
- Add regression tests for menu size, operation log attribution and form fit. Desktop validation remains required.

## 0.9.23-alpha.1

- Packaging fix: explicitly decode Cargo metadata and command output as UTF-8 on Windows; include the AI guide in distributable archives. Regression tests cover non-ASCII metadata on an ANSI locale.

- Optional SOLIDWORKS API context in the AI panel: selected host year and binding preference, direct official topic links from validated interface/member/enum names, explicitly requested bounded HTTPS HTML retrieval with visible topic checks and manual excerpt fallback. Up to four reviewed reference excerpts with URLs and provenance in the consent-gated AI request. No API credentials, project code or prompts sent to the help site; no automatic search or host execution. Synthetic extraction/context tests; live help retrieval and native host acceptance pending.

## 0.9.22-alpha.1

- On-demand model catalog discovery (GET only, no source context), asynchronous first-page catalog with searchable model selection and manual fallback; validates IDs, filters Gemini generateContent support and Ollama cloud-tagged IDs, bounds responses and reports pagination. Perplexity preset now targets the documented Orchestrator API. Synthetic catalog and local GET tests; real account interoperability pending.

## 0.9.21-alpha.1

- Experimental Focus workspace AI assistant: 13 provider presets (OpenAI GPT/ChatGPT, Gemini, Claude, DeepSeek, Grok, Mistral, Qwen, Groq, OpenRouter, Perplexity, Ollama, LM Studio, generic OpenAI-compatible), editable model IDs and session-only credentials. Explicit request preview, per-request consent, code scope, optional bounded chat history, asynchronous text-only transport and reviewed JSON code drafts with existing validation and Undo. Mock HTTP tests; live provider and host acceptance pending. See [AI integration](docs/AI.md).

## 0.9.20-alpha.1

- Explicit local workspace checkpoints (.vbasession): checksummed versioned single-file storage of current and initial standalone CFB snapshots, code drafts, tabs, selection and export preferences. Restore without external template files; preserve unfinished drafts without building them. No automatic writing, overwrites, encryption or persistent undo history. Applied designer changes are retained; uncommitted designer sessions are not.
- Workspace reference panel stages registered-library add/remove and compatible empty-target donor copy with code drafts, sharing CLI verification and protection guards. Local comparisons list added/removed/modified modules, reference groups and storage entries with bounded display; order-only changes remain reflected in summary.

## 0.9.19-alpha.1

- Focus workspace reopens canonical exported source trees using the exact bundled or explicit manifest template; optional template bundling for ordinary exports, with SHA-256 and existing source/resource validation. Local comparison against the opened snapshot includes pending drafts. Bounded in-memory project undo/redo restores drafts, form/structure snapshots and tabs; no native host validation implied.

## 0.9.18-alpha.1

- Focus project workspace opens an editable UserForm directly from its immutable snapshot, with current form code draft; the existing designer, inspector and event editor can apply a verified session and other code drafts as a new project snapshot without temporary files. Same-topology designer stream verification, code page/identity/attribute guards and cache invalidation for actual designer edits remain in force. Cancel discards only the form session, retaining the workspace and its original drafts. Sequential edits to multiple forms are supported; unsupported resource layouts still fail closed.

## 0.9.17-alpha.1

- Focus workspace: clickable literal project search results (first 100), procedure outline and jumps for Sub, Function and Property accessors, optional lexical completion from VBA keywords and project procedure names at the caret. Unicode character offsets are used for selection; comments/strings and member access are excluded from suggestions. The outline is heuristic, not a VBA parser, type checker or compiler.

## 0.9.16-alpha.1

- Workspace: create a new standalone SWP or raw BIN in memory with a generated project GUID; stage pending code together with adding, removing or renaming ordinary modules/classes and adding/importing/removing forms through the guarded structural serializer. Form insertion requires the target's existing Forms REFERENCECONTROL. Form rename is unsupported. Structural edits reject possible textual references; source export includes the exact staged template needed for later rebuilding. Read-only module declarations are respected.


## 0.9.15-alpha.1

- Focus project workspace opens an immutable standalone VBA/CFB snapshot, groups modules/classes/forms and read-only documents, keeps independent component drafts and tabs, provides lexical highlighting and atomic case-sensitive project-wide replacement. Validate attributes and code page, export a canonical new source tree (native FRM/FRX where supported or explicit code-only fallback), or rebuild to a new file without changing the original designer streams. No native VBA compilation or execution.


## 0.9.14-alpha.1

- Local UserForm VBA body editor with approximate syntax highlighting, line numbers, literal find/replace-all and guarded Initialize/selected CommandButton Click stubs. The FRM designer header and module attributes are protected; code and layout are staged together, and FRX bytes are unchanged for code-only edits. No native VBA compilation or execution.


## 0.9.13-alpha.1 — 2026-12-31

- Focus staged form editing: apply geometry, text, appearance and structural changes in memory, then save one new FRM/FRX pair. Add controls by clicking the canvas; reset to original and preserve prior snapshot on validation failure. Experimental template-free blank UserForm generation with name, caption, client dimensions and modal setting; native import acceptance pending.

## 0.9.12-alpha.1 — 2026-12-31

- Experimental Focus appearance inspector: RGB ForeColor/BackColor with default reset, ComboBox ListWidth, contiguous TabIndex reorder, verified TextProps font family/size and four effects, with approximate text/color/size draft preview. New pair only; source VBA and unrelated object records are preserved. Native host acceptance remains pending.

## 0.9.11-alpha.1 — 2026-12-31

- Experimental Focus Properties Inspector: change Caption of supported root controls and initial Value of an unrestricted TextBox in verified flat forms, with Unicode and empty-default handling. Update documented record lengths and object sizes, preserve VBA code and unrelated resources, and verify a new FRM/FRX pair. One property at a time; native host validation pending.

## 0.9.10-alpha.1 — 2026-12-31

- Experimental Focus Toolbox: add Label, CommandButton, TextBox, ComboBox and CheckBox, or remove one selected root control into a new FRM/FRX pair. Strict flat-storage validation, monotonic control IDs, contiguous TabIndex, generated names and rejection of form-local code references. Original source and unaffected resources preserved; native host validation pending.

## 0.9.9-alpha.1 — 2026-12-31

- Focus Form Designer: optional grid and drag snapping, anchor-based group alignment and equal dimensions, bounded geometry-only undo/redo history, and fractional pointer movement accumulation. Group edits are validated atomically; the verified new-pair writer is unchanged.

## 0.9.8-alpha.1 — 2026-12-31

- Experimental Focus geometry editor: drag supported root controls, edit Left/Top/Width/Height, reset staged changes and save a new adjacent FRM/FRX pair. Validated byte-field edits, full preview reparse and unrelated resource verification; no host acceptance claimed.

## 0.9.7-alpha.1 — 2026-12-31

- Experimental read-only Focus Form Designer for standalone projects and adjacent FRM/FRX pairs: saved site names, positions, types, supported control dimensions and captions. No VBA/ActiveX execution. Unsupported records are explicitly identified; rendering is approximate.

## 0.9.6-alpha.2 — 2026-12-31

- Adopt the graphite-and-blue Focus Design icon as the primary project identity across GUI, PE resources, Linux desktop, macOS bundle and README.
- Use native-resolution RGBA PNG artwork and verify the icon containers. Core VBA behavior is unchanged.

## 0.9.6-alpha.1 — 2026-12-30

- Share a single original icon master across Focus, Windows MSVC embedded PE icon resources, macOS ICNS and Linux desktop PNG. Classic Win32 smoke checks the embedded resource.
- Include a portable macOS .app with adjacent CLI, Info.plist and license notices; verify bundled headless invocation on macOS. No Developer ID signing or notarization. Add Linux desktop launcher assets.
- Add deterministic icon/container/archive tests and DPI simulation; native host compatibility remains pending.

## 0.9.5-alpha.1 — 2026-12-30

- Add cross-platform Rust/egui Focus GUI: categories, search, separate source-only creation and template rebuilding, light/dark/system themes, bilingual UI, local input path history, copyable status log, and original window icon.
- Keep the existing Win32 GUI using `--classic` on Windows x64. Both launchers use the adjacent CLI with literal arguments and never execute VBA.
- Package the Focus GUI and target-specific crate notices on Windows, Linux and macOS; add headless UI and Linux native-window smoke checks. Native VBA-host acceptance remains pending.

## 0.9.4-alpha.1 — 2026-12-30

- Add a local SWP differential probe with exact-copy, identical-stream rewrite, cache-reset/no-code-change and comment-edited controls. Verify all logical invariants before output creation and keep original/private files unchanged.
- Add hash-bound manual open/compile report validation and earliest ordered failure reporting. A byte-identical CFB control is explicitly flagged as non-distinct; no execution or host automation is attempted.
- Fix logical CFB diagnostics (schema 2): storage lengths are allocation data, not stream content; normalize them to zero.
- Expose the probe in both GUI launchers and package the test instructions. Native host acceptance remains pending.

## 0.9.3-alpha.1 — 2026-12-30

- Add a full template project export with native-style FRM/FRX pairs for every supported UserForm (manifest schema 2). Standard and class sources remain UTF-8; FRM uses the original project code page. Schema 1 code-only exports remain supported.
- Build both manifest schemas in one pass; prepare all form code and resource edits before serializing, verify every resource change and unchanged stream, reject missing, extra, malformed or mismatched component files. Exact no-change builds remain byte-identical; report changed designer streams separately.
- Normalize PROJECTCOOKIE and MODULECOOKIE to 0xFFFF in actual cache-invalidating serializations as required by MS-OVBA. No-change builds retain the original bytes. This is a specification correction, not proof of native SOLIDWORKS acceptance.
- Add synthetic multi-form and mixed module/designer change regression tests, preserve original files and reject overwrite; expose full export in both GUI launchers. Native VBE import and changed-source host acceptance remain pending.

## 0.9.2-alpha.1 — 2026-12-30

- Preserve the exact input bytes on unchanged code-only template builds and replacements, after existing protection, source and manifest checks. Do not discard performance caches for an unchanged project.
- Distinguish an exact-copy result from an experimental serialization containing changed source; retain cache invalidation for actual changes and structural operations.
- Export VBE-style form pairs without the template-only VB_Base, VB_TemplateDerived and VB_Customizable attributes. Existing-form replacement restores these values from its template if all visible attributes match exactly; unrelated attribute changes remain rejected.
- Add synthetic regression coverage for manifest and flat-folder builds and single-module replacement, including line-ending normalization.
- A manually tested SOLIDWORKS template was rejected after cache-stripping serialization of unchanged source. This remains a native-host blocker for changed-source serialization; exact copying does not demonstrate compilation or native rebuild compatibility.

## 0.9.1-alpha.1 — 2026-12-30

- Expand the native Windows launcher to all 41 CLI verbs (44 variants including native-code-page class operations); validate command coverage against CLI help.
- Add English/Russian language switching, initial OS language selection and command-line overrides. Retain entered paths during translation; CLI output remains in its original language.
- Add native open/save-file and directory pickers. Cancel preserves fields, existing output selection is rejected, new folder selection only proposes an unused child path. Keep Unicode paths losslessly in the Windows UI.
- Add resizable Win32 layout, per-monitor DPI-aware font and geometry updates. Extend Windows smoke test to both languages, all operation field configurations and asynchronous synthetic verify-build.
- Native VBA-host acceptance, interactive dialog and multi-monitor testing are still pending. No stable release or RC is declared.

## 0.9.0-alpha.1 — 2026-12-30

- Combine the 0.7–0.9 engineering previews: local diagnostic TOML with SHA-256 fingerprints of artifact, embedded VBA, source modules, ordered reference records, streams and storages; no source text or registered library paths.
- Add compare-projects and verify-build; independent in-memory builds compare logical CFB inventories and additionally report exact artifact equality. CFB timestamps are not altered. Office outer-package equality is reported separately.
- Add separate native Windows x64 Rust GUI launcher for 20 common CLI operations, asynchronous worker, literal argument forwarding and local result log. Win32 FFI isolated from safe core/CLI; no Python or shell needed for the native launcher.
- Verify archive bytes twice for the same payload and compression version, package native GUI for Windows, record binary hashes, include Russian docs, changelog and roadmap.
- Native GUI interaction, independent bit-reproducible executable builds, compiler/COM binding and all VBA-host acceptance remain pending.

## 0.6.2-alpha.1 — 2026-12-30

- Add two-step exact Win64 registered type-library path repair for standalone SWP/BIN projects, with SHA-256-bound local TOML plan and registry revalidation before writing a new copy.
- Preserve reference identity, names, descriptions, order and unrelated streams after normal cache invalidation; reject unsupported path syntax, stale/edited plans, protected targets and existing outputs. No fallback versions/locales, COM binding or library loading.
- Add CLI/GUI commands and synthetic regression tests. All native host acceptance gates remain pending.

## 0.6.1-alpha.1 — 2026-12-30

- Add read-only Windows x64 registered type-library audit using exact LIBID GUID, hexadecimal version and LCID; distinguish neutral locale, Win32-only, absent, unreadable and unsupported records. No file loading, network lookup, registry writes or automatic binding.
- Add make-host-kit with original harmless BAS/CLS sources, generated experimental SWP, Office replacement source and eight not-run basic/forms report templates.
- Add check-host-report for schema completeness, exact artifact SHA-256 and manual observations; it cannot attest that host execution occurred.
- Extend GUI command mapping, package instructions and regression tests; native compatibility gates remain pending.
- Fix parallel test temporary-directory collisions on coarse-resolution system clocks (observed on macOS CI).

## 0.6.0-alpha.1 — 2026-12-29

- Create experimental APC/SWP directly from BAS/CLS sources and the creation manifest; empirically observed empty signature envelope, no host test.
- Inspect/extract/replace source in canonical unsigned XLSM/DOCM/PPTM ZIP packages; verify unchanged part payloads and refuse unsafe/ambiguous archives.
- List, add and remove named registered references; copy a compatible donor reference block (including supported MSForms control) only into an empty-reference target.
- Batch structural validation and independent SWP creation with per-file failures, plus an optional Tk GUI preview calling the Rust CLI.
- Add native compatibility matrix and release acceptance checklist; native host, native Rust GUI and reproducibility gates are pending.

## 0.5.0-alpha.1 — 2026-12-29

- Add create-project: generate a raw Win64 MS-OVBA CFB from a strict manifest and UTF-8 BAS/CLS sources, no existing macro needed.
- Generate new unlocked PROJECT metadata, PROJECTwm, dir and cache-free code streams; optionally serialize registered type library references from explicit LIBIDs.
- Verify exact output stream bytes, metadata, source identities and lossless text; reject unsupported component kinds, duplicate names, invalid GUIDs, symlinks and existing outputs.
- Raw .bin only; SWP/APC envelope, form/control references, host compilation and native host acceptance remain pending.

## 0.4.5-alpha.1 — 2026-12-29

- Add experimental add-vbe-form for direct insertion from adjacent FRM/FRX without a donor or an existing form.
- Require a parsed Microsoft Forms REFERENCECONTROL in the target, matching explicit code page and portable ASCII form identity. Inspect reports the reference presence.
- Reconstruct VBFrame using supported properties and the documented TypeInfoVer default of zero; copy FRX resource bytes, storage classes and state bits.
- Verify exact logical designer metadata and payloads, source and all unrelated target streams. Refuse collisions, unsupported pairs, missing references and protected targets.
- Automatic reference insertion, host compilation and native host acceptance remain pending.

## 0.4.4-alpha.1 — 2026-12-29

- Add experimental add-form to import a writable UserForm from a second compatible standalone VBA container.
- Require exactly matching project code page, platform and binary reference records, supported designer identity and a collision-free canonical name.
- Preserve the donor code, module record (invalidate its cache cookie), nested designer streams, storage classes and state bits; synchronize target dir, PROJECT and PROJECTwm.
- Verify exact designer bytes, metadata and unrelated target streams before creating a new output. Neither input is modified.
- Direct standalone FRM/FRX insertion, automatic reference merging and native host acceptance remain pending.

## 0.4.3-alpha.1 — 2026-12-29

- Add experimental remove-form for existing writable UserForms with supported internal frame identity.
- Remove the declared code stream and complete designer subtree, synchronize dir, PROJECT, workspace and PROJECTwm.
- Verify remaining sources, stream payloads and CFB entry metadata; refuse ambiguous/missing designer data, protected projects and obvious references in opaque streams.
- Native host acceptance and structural form creation remain pending.

## 0.4.2-alpha.1 — 2026-12-29

- Add replace-vbe-form to replace code and opaque designer resources in one existing form using a matching FRM/FRX pair.
- Require the same resource entry topology, metadata, form identity and project code page convention. Preserve internal TypeInfoVer and root CLSID.
- Verify all stream data and entry metadata; refuse malformed or incompatible pairs, protected projects and existing output paths.
- Native host acceptance and structural designer edits remain pending.

## 0.4.1-alpha.1 — 2026-12-29

- Add experimental export-vbe-form for conventional Microsoft Forms FRM/FRX pairs using the observed wrapper convention.
- Preserve nested designer resources and verify copied entry metadata, stream bytes and wrapper geometry.
- Add verify-vbe-form and extract-vbe-form-code with explicit code page and safe adjacent resource references.
- Reject unsupported property sets, malformed resource wrappers and identity mismatches.
- Native VBE acceptance, designer import and new form creation remain pending.

## 0.4.0-alpha.1 — 2026-12-29

- Add export-form and verify-form for raw designer snapshots.
- Bind the designer to the declared module stream; capture nested storages, entry metadata, and exact stream payloads.
- Verify original/rebuilt designer data against the snapshot, including hashes, missing files and changed payloads.
- Keep form source separately in UTF-8. Native FRM/FRX conversion, control editing and VBE testing remain pending.

## 0.3.1-alpha.1 — 2026-12-29

- Add manifest-driven project export and rebuild, bound to the exact template SHA-256.
- Export conventional ordinary .cls files and accept UTF-8 or native-code-page class input.
- Add ordinary classes and extend rename/remove to supported classes.
- Verify component identity and reject unexpected files, path tampering and symlinked sources.
- Keep form code-only exports and preserve existing designer resources.
- Native host acceptance, designer FRM/FRX editing and template-free builds remain pending.

## 0.3.0-alpha.1 — 2026-12-29

- Add explicit add-module, rename-module and remove-module commands for writable standard modules.
- Synchronize module records/count, PROJECT declarations and PROJECTwm name mappings.
- Preserve native per-stream ordering in projects with the same identities but differing list order.
- Update target workspace entries on rename/remove; preserve protection data, references and designer resources.
- Verify exact source/module identities and unchanged stream payloads before creating output.
- Prevent collisions, unsupported module types, malformed name maps and obvious host metadata references.
- Class/form creation, native host compilation and project manifest are still pending.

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


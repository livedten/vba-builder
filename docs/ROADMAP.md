# Roadmap

| Milestone | Scope | Acceptance gate |
|---|---|---|
| 0.1 (alpha implemented) | Read-only CFB/OVBA reader, metadata, source extraction | Synthetic tests and private local fixtures |
| 0.2 (experimental implementation) | MS-OVBA compressor and template-based source replacement | Round-trip tests, no stale performance caches, actual host opens and runs |
| 0.3 (module/class alpha) | Add/rename/remove standard modules and ordinary classes; conventional class files and template-bound manifest | Project metadata consistency and host validation |
| 0.4 (experimental form transfer, pair insertion/replacement and deletion) | UserForm designer snapshots and native-style FRM/FRX export/replacement with identical resource topology; full template export with multiple FRM/FRX pairs and transactional source/designer rebuild; verified designer subtree deletion; donor-based insertion (matching references); direct pair insertion with existing Microsoft Forms reference; reference insertion pending | Designer and binary-resource round trips in VBE |
| 0.5 (experimental SWP creation implemented) | Template-free raw MS-OVBA CFB from BAS/CLS with explicit registered references; empirical APC/SWP envelope; compatible reference-block transfer enables FRM/FRX import | Real SOLIDWORKS 2023+ x64 test on a clean Windows machine |
| 0.6 (alpha adapter implemented) | Canonical XLSM/DOCM/PPTM extract/replace; explicit registered reference add/remove, compatible donor-block copy, local Win64 registry audit and reviewed exact registered path repair; actual rebinding pending | Independent verified fixtures for each host |
| 0.7 (diagnostics alpha) | Local TOML structural fingerprints, ordered reference records, VBA source and stream/storage comparison for standalone and embedded projects | Native binding and compiler diagnostics remain pending |
| 0.8 (repeatability alpha) | In-memory build twice, logical CFB equality, exact binary comparison reported separately, deterministic archive envelope verification and hashes | Independent bit-reproducible executable builds and native host acceptance pending |
| 0.9 (native GUI alpha preview) | Rust/egui Focus launcher for Windows/Linux/macOS (49 operation variants, category navigation, bilingual search, themes, local input history, file/folder selection, asynchronous CLI worker); classic Win32 fallback, experimental visual form preview and bounded position/size editing, grid snapping, group alignment and undo/redo, bounded flat-form Toolbox add/remove to a new FRM/FRX pair, bounded Caption and TextBox Value editing, RGB colors, ComboBox ListWidth, tab reordering and bounded TextProps, staged multi-edit sessions, blank UserForm creation and bounded form VBA body editor, multi-component workspace with project-wide replacement and snapshot-based source export/rebuild, in-memory project creation and guarded structural staging, bounded procedure navigation, clickable project search results and lexical completion, integrated workspace UserForm editing with transactional source/resource staging, exact-template source-tree reopening, bounded project history, local structural comparison and explicit local session checkpoints, staged reference edits and detailed named structural comparison, shared Focus Design artwork and embedded Windows icon and portable macOS app/Linux desktop assets, verified archives | Interactive desktop workflow, multi-monitor DPI/accessibility testing, release reproducibility and actual hosts pending |
| 1.0 | Stable release | Host compatibility matrix, regression tests, no known critical defects |

Access and AutoCAD are research targets, not promised support.

**Focus UI follow-up (0.9.24 alpha):** adaptive operation popup, operation-attributed log, consistent control colors, form canvas fit and prioritized preview. Native desktop and actual host acceptance remain pending.

**Developer tools (0.9.25 alpha):** local bounded advisory scan, documented SOLIDWORKS obsolete-member catalog, named host profiles and reusable AI instructions, baseline and proposal line diff. Next: scope-aware parser and versioned API database, interactive validation in real VBA hosts.

**Optional AI track (0.9.23 alpha):** provider-neutral text chat, explicit code scope and consent, local server support, reviewed code proposals, on-demand model discovery, opt-in versioned SOLIDWORKS topic retrieval with manual excerpt fallback. Next: live opt-in API/help interoperability, broader documentation indexing and carefully scoped external agents. AI is not evidence of native VBA compilation or host compatibility.

**Current blocker:** a manually observed SOLIDWORKS rejection of a cache-stripped unchanged template. Exact-copy handling is implemented for no-change code and complete form-pair workflows; PROJECTCOOKIE and MODULECOOKIE are normalized on actual writes; a local four-variant differential SWP probe is available to isolate failure stages. Changed-source serialization, actual VBE form import and host runtime tests are still required.

See [native host compatibility and acceptance](COMPATIBILITY.md). Local acceptance kit and fingerprint-checked report templates are available. No host release gate has been passed.


### IDE icon acceptance

The shared outline icon pass covers the activity rail, workspace commands, component rows, tabs, bottom panels and the Toolbox catalog. Fourteen root control insertion types are implemented (Label, CommandButton, TextBox, ComboBox, CheckBox, ListBox, OptionButton, ToggleButton, default Image, ScrollBar, SpinButton, TabStrip, empty Frame and two-page MultiPage). The latter two have guarded resource creation and flat leaf editing (add/remove, geometry, Caption/Value, supported color/font/ListWidth/TabIndex) for recognized generated containers, not arbitrary topology editing. Remaining work: desktop screenshot comparison in both themes and DPI scales, picture/range properties, nested reparenting and parent resizing, parent container removal and editing, additional child properties, and live host validation. RefEdit remains Excel-specific.

The form source editor offers a bounded documented event catalog for the form and selected controls, including selected typed parameter signatures. Generated Frame/MultiPage leaf controls support on-canvas selection and movement with grid snapping; MultiPage design tabs are clickable. Broader typed events, native host compilation, arbitrary topology editing, and desktop acceptance remain pending.

Local IDE layout persistence covers the explorer, workspace panel visibility, form inspector width and designer grid/zoom settings. Docking rearrangement and multi-monitor window restoration are not yet implemented.

Verified root and generated-container leaf controls now support bottom-right mouse resizing, canonical leaf duplication, and independent TabIndex reordering. An application-local clipboard now transfers canonical leaf objects between forms and verified generated container surfaces, with fresh destination IDs/names and no VBA event transfer. Unsupported native sites, full container topology editing and host validation remain pending.

Canvas context menus and focus-scoped copy/paste/duplicate keyboard commands are implemented for the verified leaf subset; root background is a paste destination. Native desktop shortcut/focus acceptance remains pending.

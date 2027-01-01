# IDE visual baseline — 0.9.27-alpha.1

User-approved reference: screenshot IMG_5539.webp, plus earlier UserForm designer mockup. This is a minimum acceptance baseline, not a claim of implementation.

- Compact title bar: VBA Builder and active project filename; no X suffix.
- Menu: File, Edit, View, Project, Build, AI. Localized Russian/English.
- Toolbar: recognizable vector icons for open, save as, undo, redo, search, validate and build; wire to real existing operations. Do not imply VBA compilation.
- Persistent narrow activity rail: explorer, search, source control, diagnostics, AI, settings. Unimplemented features must be disabled and labeled, not simulated.
- Resizable full-height explorer with project root, modules, forms, classes, documents and references; colored type icons, context actions and add component.
- Central tabbed source editor, line numbers, VBA highlighting, maximized editing area. File operations and advanced settings must not occupy permanent vertical space.
- Double-click a UserForm to open its actual FRM/FRX-derived designer, with Code/Designer switch, vertical Toolbox and right properties inspector. No fabricated controls or exact-fidelity claims.
- Collapsible bottom Problems/Output panel; distinguish actual validation results from native host acceptance.
- Compact status bar with actual format, code page and available cursor position; do not infer host architecture or binding mode without evidence.
- Dark theme matching the reference, coherent light theme, adjustable panel widths and DPI-aware icons.
- Preserve Rust core, existing operations, source safety and previous releases.

## Release gates

Pass formatting, tests, Clippy, release build and applicable GUI smoke checks. Obtain actual desktop screenshots of editor and designer and compare layout against reference before claiming visual acceptance. Native SOLIDWORKS testing remains separate. Do not publish a visually accepted release based on compilation alone.

## 0.9.28 implementation audit

The current editor has a project tree, tabs, syntax highlighting, procedure navigation, draft history, search, an integrated form designer, vertical toolbox, component inspector, and basic output/validation tabs. These are implementation observations, not visual acceptance.

Remaining acceptance work, in priority order:

1. Replace the outer workspace scroll layout with bounded, independently scrollable editor, explorer, inspector and bottom panels. Keep toolbar and status visible.
2. Consolidate real commands into one compact toolbar; remove duplicate permanent controls. Preserve safe Save As and explicit discard behavior.
3. Dock UserForm properties beside the canvas; retain control selection, geometry, text/style editing and supported structure edits. Do not claim exact MSForms fidelity.
4. Provide persistent validation results and distinguish errors, warnings and informational messages; do not simulate native VBA compilation.
5. Persist panel sizes, visibility and editor preferences; verify narrow windows, DPI scaling, light/dark themes and keyboard focus.
6. Add symbol navigation and completion improvements, then consider Git integration and host-dependent debugging separately.
7. Capture actual desktop screenshots and compare against the approved baseline; pass all CI gates before release.


## Outline icon pass

Shared egui vector primitives provide consistent 18-point icons without relying on system glyphs, with theme-adaptive strokes and semantic component colors. The two-column designer Toolbox shows Pointer plus all 15 control icons in the supplied reference. Choosing a supported control enters placement mode; Pointer or Escape cancels it. Unsupported control insertion remains disabled with an explanation, including Excel-only RefEdit. The subsequent serializer pass adds ListBox, OptionButton and ToggleButton, and bounded size-only Image, SpinButton and ScrollBar records, so twelve flat-form control types can now be inserted, including TabStrip. Frame and MultiPage have a bounded native-storage read-only preview; insertion requires topology-changing FRX/SWP replacement support. This is not a screenshot-based desktop acceptance result.

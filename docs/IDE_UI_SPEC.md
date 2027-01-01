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

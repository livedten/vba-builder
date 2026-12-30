# Experimental rebuild (0.3.1-alpha.1)

## Procedure

1. Keep a backup of an existing, unlocked standalone SWP template.
2. Run `vba-builder export-project template.swp sources`.
3. Edit only existing UTF-8 code files; retain the module-level attributes including VB_Name. Form code files are not designer layouts.
4. Run `vba-builder build-project template.swp sources rebuilt.swp`.
5. Run `vba-builder validate rebuilt.swp`.

For a single module use `vba-builder replace template.swp Main sources/modules/Main.bas patched.swp` (when that is its actual exported path). The legacy flat extract/build workflow remains available.

The serializer verifies the output before exclusive creation of a new output file. If all code is unchanged after line-ending normalization (and, for schema 2, all logical designer resources match), it creates an exact byte-for-byte copy without changing any stream. This is not a native rebuild or compilation. When source or designer data changes, it removes recognized compiled/performance caches from the copy rather than retaining stale code, and checks all remaining non-code stream payloads. If saving fails, review and remove any partial output manually. The template is never overwritten.

## Host acceptance gate: SOLIDWORKS 2023+ x64

The preceding steps verify binary structure and source, not VBA syntax or runtime behavior. Test in an installed licensed SOLIDWORKS instance with existing macro security settings:

- Use a harmless test macro that displays a message, or a controlled test fixture with no destructive operations.
- First open the original in the VBA editor and check it runs normally.
- Rebuild a copy containing a deliberate harmless text change, e.g. a MsgBox message.
- Open the copied SWP using Tools → Macro → Edit; verify the VBA project tree, references and form design.
- Use Debug → Compile in the VBA editor. Verify that the changed behavior is actually executed, and the original macro is unchanged.
- For forms: open the designer and test controls, images and event handlers in a disposable document.
- Record SW version/service pack, Windows version, exact observed result, and sanitized diagnostics. Do not publish private template files.

Do not lower macro security settings, bypass protections, or publish a macro as runnable on the basis of structural checks alone.

## Limits

Standalone CFB projects only; no new form or designer-backed class creation, no designer import, no ZIP Office adapters. An existing template is required. Code-page loss and an incompressible final partial chunk are rejected instead of silently corrupting data. The build command does not infer module identity changes. Dedicated module/class operations are documented in [STRUCTURE.md](STRUCTURE.md). The ten-byte empty APC signature marker is recognized empirically; actual host validation remains pending.

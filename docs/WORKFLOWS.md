# Combined alpha workflows

All operations below are offline serialization and structural checking, not VBA
compilation or native host execution. Use new output paths, and keep a known-good
original. See COMPATIBILITY.md for the real-host test gate.

## Create SOLIDWORKS APC/SWP from scratch

```powershell
vba-builder create-swp project.toml MyMacro.swp
vba-builder validate MyMacro.swp
```

The same BAS/CLS manifest documented in CREATE.md is used. The generator creates
the observed APC hierarchy, cache-free VBA metadata, and the known empty signature
marker. It does not copy an existing macro, does not create a digital signature,
and does not automatically infer SOLIDWORKS type libraries. This envelope is an
empirical experimental implementation, not a documented SWP writer or proof
that SOLIDWORKS will open the file. Production acceptance is pending.

### Multiple forms and libraries

For a target with **no** references, copy a compatible donor's reference block:

```powershell
vba-builder copy-references MyMacro.swp CompatibleDonor.swp MyMacroRefs.swp
vba-builder add-vbe-form MyMacroRefs.swp Settings.frm Settings.frx 1251 MyMacroForm.swp
vba-builder add-vbe-form MyMacroForm.swp Dialog.frm Dialog.frx 1251 MyMacroTwoForms.swp
```

The donor must use the exact same platform and code page; only registered
libraries and at most one Microsoft Forms control reference are supported.
No donor module, source text, designer object or protection data is copied by
copy-references. The reference block may contain local paths; those are not
resolved, and the donor's reference metadata is copied exactly. Use a donor
you trust from the same intended host. The forms must be compatible native-style
FRM/FRX pairs. A native VBE import test remains necessary.

For individual registered references, write a reference TOML (same fields as an
entry in a creation manifest, without the [[references]] heading), then:

```powershell
vba-builder list-references MyMacroRefs.swp
vba-builder add-reference MyMacroRefs.swp library.toml Added.swp
vba-builder remove-reference Added.swp ExampleLibrary Removed.swp
```

Control/project reference removal and common built-in reference removal are
refused. These commands do not update referencing VBA statements, resolve
installed libraries or validate host compilation.

## Office adapter

```powershell
vba-builder office-inspect Workbook.xlsm
vba-builder office-extract Workbook.xlsm vbaProject.bin
vba-builder office-replace Workbook.xlsm Main Main.bas WorkbookNew.xlsm
```

Also supported experimentally: canonical macro-enabled Word .docm and
PowerPoint .pptm. The adapter checks the canonical main/VBA relationships and
content types; it extracts the exact VBA part or rebuilds an existing
standard/class/form code module, without changing the component set.
All unchanged package part payloads are SHA-256 verified; ZIP directory layout
and metadata are not promised byte-identical. No Office document module edits,
new host documents, macro-enabled conversion, relationship restructuring,
automatic reference binding or supplemental-data regeneration.
Conservative limits: ZIP32 only, deflate/store only, at most 4096 entries,
128 MiB compressed and 512 MiB expanded total; ambiguous, signed, encrypted,
noncanonical and unsafe archives are refused. XML namespace declarations and
flat relationship/content-type records must use the supported canonical layout.
Office acceptance is pending.

## Batch processing

```powershell
vba-builder batch-validate C:\Macros
vba-builder batch-create-swp C:\Projects C:\NewMacros
```

Validation scans immediate regular .bin/.swp/.xlsm/.docm/.pptm files; no recursion,
no macro execution. Creation looks for project.toml in each immediate project
subdirectory and creates one experimental SWP per folder in a new output
directory. Each file is independently verified. An error in one project does not
discard previously verified outputs; the command identifies failures and exits
nonzero. Existing output directories are refused.

## Optional GUI preview

The optional Python 3/Tkinter front end calls the native Rust CLI without a
shell. It uses no additional Python libraries and never runs VBA. In CI
packages, extract the archive and run from the extracted directory:

```powershell
python vba_builder_gui.py
```

On Linux/macOS, use python3 and install your distribution's Tk support if
necessary. The GUI can be pointed to an alternate CLI with --cli. It provides
file selectors, explicit output paths and a result log for the common
operations. CLI command mapping is tested headlessly; native GUI rendering and
interactive workflows still require desktop testing. This is a lightweight
preview, separate from the native Rust GUI below.

## Local registry diagnosis and native testing

```powershell
vba-builder audit-references MyMacro.swp
vba-builder make-host-kit HostKit
vba-builder check-host-report HostKit/reports/solidworks-basic.toml HostKit/BuilderProbe.swp
```

The registry auditor runs only on Windows x64 and accepts Win64 VBA projects,
including canonical Office containers. It queries the exact TypeLib GUID,
hexadecimal version and LCID using the 64-bit registry view. A neutral LCID,
Win32-only registration, missing entry, unsupported reference or unreadable
entry is explicitly distinguished. It compares registered and declared path
text without expanding variables, opening any path, loading COM/DLLs,
changing registry keys or automatically selecting another version.
An exact registration is **not** proof that a library file exists or loads.
Microsoft Forms control records may report the original typelib registration,
but control binding requires review. The strict command returns nonzero for
any non-exact registered path, unsupported/control entry, or empty reference
set. No local registered path is printed.

The test kit contains only synthetic reviewed source, an experimental SWP,
an Office replacement module, and basic/forms reports for SOLIDWORKS, Excel,
Word and PowerPoint. Every case starts not-run. See HOST_TEST.md. The report
checker requires matching artifact SHA-256, builder version, host metadata
and observations, but never certifies compatibility from a report alone.

### Review and repair registered reference paths (Windows x64)

```powershell
vba-builder plan-reference-paths MyMacro.swp LocalPaths.toml
# Review the original LIBIDs and new paths in LocalPaths.toml locally.
vba-builder apply-reference-paths MyMacro.swp LocalPaths.toml MyMacro-repaired.swp
vba-builder audit-references MyMacro-repaired.swp
```

The plan contains local machine paths and the source artifact SHA-256; keep it
private and do not commit it. The apply command regenerates the exact plan from
the current input and registry; edited or stale plans are rejected. Only exact
GUID, version, LCID and Win64 registrations with conservative drive-letter paths
representable in the project code page are eligible. No locale/version fallback,
environment expansion, filesystem probes, library loading, registry writes or
COM binding. Unsupported/control/project references remain unresolved. No changes
means no output project. The source remains untouched, and normal cache
invalidation is applied to the new unsigned/unprotected copy. A matching path is
not proof that the file exists or can be bound. Test the result in VBE. Only
standalone .swp and raw .bin are supported; Office package repair is not yet supported.


## Native Rust GUI (classic Windows x64 preview)

The default launcher is now [Focus](FOCUS.md) on Windows/Linux/macOS. Add `--classic` to the Windows x64 GUI command below to use this older interface.

Extract the Windows CI package and run `vba-builder-gui.exe`. Keep
`vba-builder.exe` beside it. No Python installation is needed.
Choose one of 49 operations (all CLI verbs plus the three native-code-page
class variants), enter local paths or use **Browse… / Обзор…** and select
Run operation / Выполнить. A file dialog chooses an existing input or a new
file path; choosing a new directory selects an existing parent and suggests
an unused child path without creating it. Edit that proposed path as desired.
Existing outputs remain forbidden by the CLI. Cancel leaves fields unchanged.
The interface can switch between English and Russian without clearing fields;
the initial language follows the Windows UI language (Russian/Belarusian →
Russian, otherwise English). Use `--ru` or `--en` to override. CLI output and
system dialogs may remain in their respective languages.

The GUI starts only the adjacent CLI with a fixed command allowlist and literal
arguments, never a shell or VBA host. The operation runs asynchronously and the
window displays the exit status and log; closing is disabled while writing.
The native window supports resizing and per-monitor DPI handling, with fonts
and controls scaled. CI tests both languages, operation metadata, DPI geometry,
and the asynchronous launcher running a synthetic verify-build. Manual file
picker, multi-monitor, accessibility and full interactive workflows are still
pending. The optional Tk GUI remains available cross-platform.

## Local fingerprints and repeatability

```powershell
vba-builder diagnose MyMacro.swp LocalDiagnostic.toml
vba-builder compare-projects MyMacro.swp MyMacro-new.swp
vba-builder verify-build project.toml swp
vba-builder verify-build project.toml bin
```

The diagnostic is based on one bounded read of the artifact. It fingerprints
source text, exact ordered reference records and every CFB stream/storage
(including designer data). It records names and hashes, not VBA source or
registered paths. Keep the report private. A comparison reports artifact-byte
equality, embedded-project byte equality and logical CFB inventory equality
separately. Logical comparison does not cover CFB allocation, CFB timestamps or
outer Office document contents. A difference returns nonzero. A match does not
prove VBA syntax, compilation, native binding or document-content equality.
Verify-build serializes the inputs twice in memory and checks logical equality;
actual binary equality may differ because CFB creation writes timestamps.

CI creates the release archive twice from the same existing binary/doc payload,
checks byte equality and reads back the archive. BUILD-INFO contains the compiler,
commit and binary hashes, and SHA256SUMS covers the archive. This is deterministic
packaging with identical inputs and compressor versions, not an independently
reproduced compiler binary or stable release.

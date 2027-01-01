# Local native-host acceptance kit (experimental)

The kit is generated with `vba-builder make-host-kit NewFolder`. No VBA host is
launched and no private files are used. The output folder must not exist.

## SOLIDWORKS 2023+ Windows x64

1. Keep the original kit and review modules/MainModule.bas and modules/ProbeClass.cls.
   They contain only a class returning 42 and a message box.
2. First attempt to open BuilderProbe.swp in SOLIDWORKS through the normal
   macro editor command. The new SWP deliberately has no references, so the
   host may reject it or report missing libraries. Document the result.
3. For the primary reference-aware test, create a **new blank macro** in that
   exact SOLIDWORKS installation and save it as a donor. Do not copy any
   private production macro. Then run:

       vba-builder copy-references BuilderProbe.swp BlankDonor.swp ProbeWithReferences.swp
       vba-builder audit-references ProbeWithReferences.swp

   This copies only compatible reference records and retains the harmless
   source. Do not lower macro trust/security settings or bypass prompts.
4. Open the new copy in the VBE, review the modules, class, Cyrillic comment and
   Tools > References. Use Debug > Compile. Only if the code is reviewed and
   compile succeeds, run Main. Expected visible result: "VBA Builder: 42".
5. Save as a **new** file, close and reopen, then compile and run again.
   Record the actual result even if the operation fails. Verify that the
   original kit artifact is unchanged and that an existing output is refused.
6. For the separate forms profile, create a harmless UserForm in your blank
   donor in the VBE, with a known button event showing a fixed message; export
   the FRM/FRX and import using add-vbe-form with the correct code page and
   reference-aware target. Inspect the designer and test the event manually.

## Excel, Word and PowerPoint

Create a new harmless macro-enabled .xlsm, .docm or .pptm in the real host
with small visible test content (e.g. a cell, sentence or slide).
Import modules/MainModule.bas and modules/ProbeClass.cls in the VBE, save, then use
the native host to verify the original project compiles and runs.

    vba-builder office-inspect Input.xlsm
    vba-builder office-replace Input.xlsm MainModule OfficeReplacement.bas Output.xlsm
    vba-builder audit-references Output.xlsm

Use the equivalent extension for Word and PowerPoint. Open the rebuilt copy,
check the original document content and macro-related resources, compile and
run the reviewed Main procedure. Expected message: "VBA Builder Office: 42".
Repeat after saving and reopening a new copy. A separate form-enabled fixture
is required for the forms profile; create it in the real VBE before replacement.

## Fill a local report

The reports/ folder contains basic and forms TOML templates for each host.
Every status defaults to "not-run"; never mark a test passed before executing
it. Each pass/fail requires a short factual observation in evidence.

Record the exact host/Windows/VBA build, x64, test date (YYYY-MM-DD) and
the builder Git commit (from BUILD-INFO.txt in the CI package). Set
artifact_sha256 to the exact **input artifact tested** (e.g. reference-aware
SWP or rebuilt Office document), before reopening/saving it in the host:

    Get-FileHash .\ProbeWithReferences.swp -Algorithm SHA256

Update the matching report's artifact_sha256 and check the report using the
same builder version:

    vba-builder check-host-report reports\solidworks-basic.toml ProbeWithReferences.swp

The checker validates report completeness, required cases and artifact SHA-256.
It does not verify that you actually performed the tests, certify compatibility
or publish any report. The CLI never sends data to GitHub. Retain reports
locally; share only reviewed evidence without personal paths or private code.
A complete basic report is not a complete host release gate: forms, other
supported operations and regression coverage remain separate requirements.

For investigating rejection of a known-good template after rebuilding, use the separate [differential four-variant SWP probe](REBUILD_PROBE.md). It is not a full native acceptance test.

### Workspace checkpoint / reference edit regression (alpha)

For a disposable, original synthetic test project, open it in Focus workspace. Edit
a module, apply a supported form change if available, save a new local session,
close the workspace, restore the session and verify its drafts/tabs and comparison
baseline. Save the restored project as a new SWP or supported target. If testing
registered-reference editing, use a test library that is legitimately installed
in the target host; inspect the native reference list and compile in that host.
Never save over the original. Record the exact input/output hashes and host
version in the existing evidence workflow; a successful session restore is not
a passing native-host test. Session files contain complete VBA snapshots and
must not be attached to public evidence or committed.

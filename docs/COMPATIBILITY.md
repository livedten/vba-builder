# Native host compatibility and 1.0 release gate

Status for 0.9.16-alpha.1: experimental. **No native VBA host has yet passed
the complete acceptance suite.** Rust tests and CI builds do not establish
VBE compatibility.

| Host | Intended format | Structural test coverage | Actual host test |
|---|---|---|---|
| SOLIDWORKS 2023+ Windows x64 | SWP | Synthetic create/rebuild, form import and reference transfer; empirical envelope geometry | Failed: cache-stripped unchanged template could not open; changed-source native acceptance pending |
| Excel Windows x64 | XLSM | Synthetic canonical ZIP, VBA part extract and source replacement | Pending |
| Word Windows x64 | DOCM | Synthetic canonical ZIP, VBA part extract and source replacement; supplemental data unchanged | Pending |
| PowerPoint Windows x64 | PPTM | Synthetic canonical ZIP, VBA part extract and source replacement | Pending |
| Access / AutoCAD | ACCDB / DVB | Research only; no claimed adapter | Not supported |
| 32-bit VBA / Mac VBA hosts | Other variants | No native acceptance | Not supported by the Win64 creation profile |

The local [acceptance kit](HOST_TEST.md) creates source files, an experimental SWP and eight host/profile report templates. The report checker verifies completeness and artifact SHA-256 only; manual evidence is not independently verified.

## Manual native acceptance (one clean copy, one known-good host)

Record host edition and exact version/build, Windows version, architecture,
VBA version, file hash, builder version and Git commit. Use deliberately
authored harmless fixtures; never publish private macro code or paths.

1. Open a copy of the generated SWP or rebuilt Office file in the intended
   host. Do not lower macro security settings or bypass trust prompts.
2. Open the VBE and verify the standard modules, ordinary classes, and each
   UserForm (if present). Confirm names, readable source, Cyrillic, designer
   controls and resources.
3. Review Tools > References and resolve missing libraries normally; verify the
   intended reference set and compilation via Debug > Compile.
4. Run only a known harmless test macro that you authored and have reviewed.
   Record the observed result.
5. Save as a new copy, close and reopen. Check compilation and runtime again.
   For Office verify unaffected document content and macro-related resources.
6. Verify user-facing failure cases, backup preservation and no overwrite.

Record each test as pass/fail/not run with reproducible evidence, not merely
that an artifact downloaded or a ZIP/CFB parser accepted it. Do not mark the
host supported until all relevant cases pass. A stable 1.0 release requires
the published compatibility matrix with genuine native-host test evidence,
regression tests, release packaging and no known critical defects.

The 0.9.18 alpha workspace can stage verified form layout/resources and code together using the same topology-preserving resource replacement. This is format-level regression coverage only, not a passed native host acceptance gate.

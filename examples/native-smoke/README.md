# Native host smoke fixture (manual setup)

Original synthetic VBA source, deliberately independent of CAD models, Office documents, external files and COM references to other applications. This is a **manual test fixture**, not a precompiled macro or verified native test result. It is intended for a disposable newly created project. Do not use production files or change macro security settings.

## A. Standard module and class test

1. In SOLIDWORKS 2023+ x64 (or an Office VBA7 host), create a new blank disposable macro/project and save a backup. In SOLIDWORKS use Tools > Macro > New. In an Office host use a disposable macro-enabled document.
2. In VBE import `SmokeMain.bas`, `SmokeMath.bas`, and `SmokeCounter.cls`. In the disposable SOLIDWORKS macro remove a generated default module if it also declares `main`. Do not import the optional form launcher yet.
3. Use Debug > Compile. Run `SmokeMain.main`. The expected message is `VBA Builder smoke: PASS`. The fixture checks class state, properties, method calls and a cross-module function.
4. Save, reopen, compile and run again. Record actual outcome, host version/build and Windows version. The fixture itself makes no changes to any CAD model or document.

## B. UserForm test (optional, required for form compatibility claims)

1. In the same disposable project, insert a new UserForm and name it `SmokeForm` in the Properties window.
2. Add a Frame, inside it a TextBox named `txtInput`, a Label named `lblResult`, and a CommandButton named `cmdCheck` with caption **Check**. Add a separate CommandButton named `cmdClose` with caption **Close**. Optionally add an Image control with an original harmless test image; do not use confidential assets.
3. Paste `SmokeForm.code.txt` into the form's code window (it is not a native FRM). Import `SmokeFormLauncher.bas` only after the form exists. Compile and run `SmokeFormLauncher.ShowSmokeForm`. The initial input should be `Test` and label `Ready`; pressing Check should show `Length: 4`. Enter `Hello`, press Check, and verify `Length: 5`. Close should unload the form.
4. Export the form with VBE to a fresh folder (FRM/FRX); retain these original synthetic exports locally. Save the original disposable project.

## C. Test a VBA Builder rebuilt copy

For standalone SWP, use the commands from the tested alpha version, for example:

```powershell
vba-builder.exe export-project SmokeOriginal.swp smoke-src
# Change the visible PASS message in modules/SmokeMain.bas to a distinguishable string.
vba-builder.exe build-project SmokeOriginal.swp smoke-src SmokeRebuilt.swp
vba-builder.exe validate SmokeRebuilt.swp
```

Open the rebuilt copy in SOLIDWORKS. Verify the component tree, compile, run the changed message, open the form designer, and repeat the form behavior. Save and reopen. Keep the original unchanged. If a form snapshot is available, compare it using `export-form` and `verify-form` before and after the code rebuild.

For experimental VBE-style FRM/FRX export, import the candidate pair into a separate blank disposable project and compare the control tree, appearance, events and re-exported resources. Do not consider the pair valid merely because the utility reports readable CFB structure.

## Record results

| Field | Value |
|---|---|
| Host / edition / service pack | |
| Windows version and architecture | |
| VBA Builder version and commit | |
| Original compile / run | Pending |
| Rebuilt compile / run | Pending |
| Class/module structure | Pending |
| Form design, controls and interaction | Pending |
| Save / reopen | Pending |
| Original file unchanged | Pending |
| Notes | |

Use [the 1.0 compatibility gate](https://github.com/livedten/vba-builder/issues/3) to report sanitized actual results; do not upload private macros, CAD data, personal paths or production templates. The test data is synthetic and source-only. No native acceptance has yet been claimed.

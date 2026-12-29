# Component management (0.4.5-alpha.1)

These operations serialize copies of existing unlocked standalone CFB VBA projects. No VBA code is executed and the original file is not modified.

## Add a module

Create a UTF-8 standard module with an exact matching name attribute:

```vb
Attribute VB_Name = "Utilities"
Option Explicit

Public Sub Hello()
    MsgBox "Hello"
End Sub
```

```powershell
vba-builder.exe add-module Template.swp Utilities Utilities.bas Added.swp
```

## Rename a module

```powershell
vba-builder.exe rename-module Added.swp Utilities Helpers Renamed.swp
```

The module stream, its VB_Name attribute, directory name records and relevant PROJECT/PROJECTwm entries are updated. The tool does not rewrite calls or references in any other VBA source, external application or toolbar. Review them before compiling.

## Remove a module

```powershell
vba-builder.exe remove-module Renamed.swp Helpers Removed.swp
```

The target module's stream and corresponding metadata are removed from the copy. This does not remove its callers or prevent VBA compile errors. The last module cannot be removed.

## Remove an existing UserForm

```powershell
vba-builder.exe remove-form Template.swp Dialog Removed.swp
```

This separate command removes the target code stream and the complete designer
subtree identified by MODULESTREAMNAME. The internal VBFrame must uniquely
match the form, with a supported root class and primary form stream. It updates
the BaseClass declaration, workspace, directory and name map. It refuses
obvious references in unknown streams outside the removed subtree, including
other designers. It does not rewrite VBA references; compilation in the host
is required. Only conservative ASCII identifiers are supported for deletion.

## Add a form from a compatible donor

```powershell
vba-builder.exe add-form Template.swp Donor.swp Dialog Added.swp
```

The exact donor form name and its supported designer subtype are required.
Both containers must be unlocked and have the same project code page,
platform and byte-identical reference records. The form's complete designer
tree, code and module metadata are copied into a new output. The code cache
cookie and offsets are reset. Existing target components are retained. The
form is not renamed and library references, calls to other modules, host
metadata and compiled caches from the donor are not imported automatically.
See [form workflows](FORMS.md).

## Safety and scope

- Existing, writable standard modules, supported ordinary classes and explicitly supported UserForm import/deletion. New names are conservative ASCII identifiers of at most 31 characters. Reserved names/collisions are rejected; the host compiler is the final authority on VBA identifiers.
- Direct FRM/FRX insertion is limited to projects with an existing Microsoft Forms control reference and matching code page (see [form workflows](FORMS.md)). Automatic reference insertion, form renaming and document structural changes are not supported. Unsupported class attributes and designer-backed classes are rejected for structural changes. Ordinary code edits of existing classes/forms remain supported through build/replace. See [class files](PROJECT.md).
- Exact PROJECT/PROJECTwm identity checks; native alternate ordering is preserved when the map matches one known ordering byte-for-byte.
- The builder refuses obvious references to changed names in opaque host streams instead of trying to edit undocumented metadata. This check is conservative, not a complete host dependency analysis.
- Protected projects, unknown signature streams, unsupported encoding and pre-existing output files are rejected.
- Unrelated streams are verified byte-for-byte and CFB entry identities, CLSIDs and state bits are checked (not timestamps or allocation). The output is read back and checked for expected module identities, order, types and source text.
- Always re-extract after a structural edit; the build command requires the module set of the current template.
- Test a copy in the installed VBA host, including compilation, references, forms and toolbar entry points. See [REBUILD.md](REBUILD.md).

The new file is experimental, not a verified executable macro until the native host has successfully compiled and run it.

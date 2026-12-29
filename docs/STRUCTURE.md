# Module and class management (0.3.1-alpha.1)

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

## Safety and scope

- Existing, writable standard modules and supported ordinary classes only. New names are conservative ASCII identifiers of at most 31 characters. Reserved names/collisions are rejected; the host compiler is the final authority on VBA identifiers.
- Form/document creation and structural changes are not supported. Unsupported class attributes and designer-backed classes are rejected for structural changes. Ordinary code edits of existing classes/forms remain supported through build/replace. See [class files](PROJECT.md).
- Exact PROJECT/PROJECTwm identity checks; native alternate ordering is preserved when the map matches one known ordering byte-for-byte.
- The builder refuses obvious references to changed names in opaque host streams instead of trying to edit undocumented metadata. This check is conservative, not a complete host dependency analysis.
- Protected projects, unknown signature streams, unsupported encoding and pre-existing output files are rejected.
- Unrelated streams are verified byte-for-byte. The output is read back and checked for expected module identities, order, types and source text.
- Always re-extract after a structural edit; the build command requires the module set of the current template.
- Test a copy in the installed VBA host, including compilation, references, forms and toolbar entry points. See [REBUILD.md](REBUILD.md).

The new file is experimental, not a verified executable macro until the native host has successfully compiled and run it.

# UserForm designer snapshots (0.4.0-alpha.1)

This stage adds lossless read-only extraction and verification of existing designer
storage. It does NOT generate VBE-importable FRM/FRX files, add new forms, edit controls
or execute VBA.

```powershell
vba-builder.exe export-form Original.swp Dialog Dialog.snapshot
vba-builder.exe verify-form Original.swp Dialog Dialog.snapshot

# Edit the UTF-8 code, keeping module attributes and component name.
vba-builder.exe replace Original.swp Dialog Dialog.snapshot/code.frm.txt Updated.swp
vba-builder.exe verify-form Updated.swp Dialog Dialog.snapshot
```

The snapshot contains:

```text
Dialog.snapshot/
  code.frm.txt
  designer.toml
  streams/
    0001.bin
    0002.bin
    ...
```

The manifest includes the module name, declared stream name, code page, full relative
CFB entry identities, entry types, CLSIDs, state bits, lengths and SHA-256 for each
stream. Nested storages and empty entries are included. Stream bytes are stored
without modification. Generated numeric names keep logical CFB names (which may
contain control characters) separate from filesystem paths. Timestamps and CFB sector
allocation are not part of this snapshot. No stream content or private paths are
written into the public repository.

Verification checks the designer against the original or rebuilt file and verifies
every snapshot stream byte-for-byte, rejecting unexpected or missing streams and
symlinked inputs. Code is separate and can change. Matching designer snapshots do
not prove correct control behavior or valid VBA compilation.

Designer identity comes from the declared MODULESTREAMNAME at the VBA project root;
the required VBFrame and primary form stream must exist. Unknown payloads are kept
opaque. See [MS-OVBA designer storages](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/f614ae64-1b3d-47be-a166-0e10b8230026),
[VBFrame](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/0c41936d-7c18-4ec6-8229-544fdd7408b3)
and [MS-OFORMS parent controls](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oforms/5eec5f0d-d53e-479f-a82f-bbb688ebe65a).

Next: study actual native VBE-exported FRM/FRX pairs, verify their binary layout,
define supported control types, then implement conversion and test native import
and export. Do not label raw CFB stream snapshots as FRX files.

## Experimental VBE-style FRM/FRX pair (0.4.1-alpha.1)

```powershell
vba-builder.exe export-vbe-form Original.swp Dialog Dialog.vbe
vba-builder.exe verify-vbe-form Dialog.vbe/Dialog.frm Dialog.vbe/Dialog.frx 1251
vba-builder.exe extract-vbe-form-code Dialog.vbe/Dialog.frm Dialog.vbe/Dialog.frx 1251 Dialog.code.txt
vba-builder.exe replace-vbe-form Original.swp Dialog Dialog.vbe/Dialog.frm Dialog.vbe/Dialog.frx Updated.swp
```

The pair is written in the project's original code page. Verification and code extraction
require an explicit code page; do not assume 1251 for every project. Extracted code is UTF-8, and reflects the external FRM representation, not the complete internal module header. For code-only editing use the .frm.txt from export-project. Native-style export omits the template-owned VB_Base, VB_TemplateDerived and VB_Customizable attributes when present. Existing-form replacement restores these only from the verified original template when all visible attributes match exactly.
Existing output paths are refused.

This supports conventional Microsoft Forms UserForms with known VBFrame properties and portable
identifiers (including Cyrillic), an adjacent FRX file referenced at offset zero, and the
empirically observed 24-byte external wrapper. The payload is a CFB v3 container; its root is
assigned the Microsoft Forms UserForm class. VBFrame properties are rendered as an external
FRM header (the internal TypeInfoVer property is omitted), and all other designer streams are
copied without alteration. Nested storages, empty entries, CLSIDs and state bits are verified;
original CFB allocation and timestamps are not reproduced. The wrapper length and geometry
convention are empirical, not a normative Microsoft specification; unexpected variants are refused.
No form controls are interpreted or executed. The verifier checks container structure, not the
semantics of each control payload.

**Native VBE import acceptance is pending.** Do not use generated pairs in a production project
until verified in a disposable copy. The code-extraction path does not import the FRX design into a SWP. See the subsequent existing-form replacement and donor-based insertion commands. See the [native acceptance gate](https://github.com/livedten/vba-builder/issues/1).

## Replace an existing form (0.4.2-alpha.1)

```powershell
vba-builder.exe replace-vbe-form Original.swp Dialog Dialog.vbe/Dialog.frm Dialog.vbe/Dialog.frx Updated.swp
```

This experimental command reads the pair using the original project's code page.
Only pairs in the template's native code page are supported. The form name,
logical designer entry topology, storage/stream metadata and root designer
class must match. The existing VBA source is rebuilt using the normal protection,
signature and attribute checks. The command replaces existing opaque resource
streams and known VBFrame properties; it retains the project's original internal
TypeInfoVer and designer root CLSID. All stream payloads and entry metadata
are verified before writing a separate output. Timestamp and sector-allocation
differences are not compared. No execution of VBA or designer controls occurs.

The command does not create, rename or delete a form or its storage entries.
It cannot infer whether a changed opaque resource is semantically valid or whether
a control change remains compatible with its VBA events. Even with identical
topology, test the output in a disposable native host. Do not equate structural
validation with correct layout, compilation or execution.


## Remove an existing form (0.4.3-alpha.1)

```powershell
vba-builder.exe remove-form Original.swp Dialog WithoutDialog.swp
```

Experimental structural deletion, not an edit to the original file. The
command requires a writable UserForm, a supported internal VBFrame with
matching name, a primary designer stream, and matching project metadata.
The declared module's code and complete designer subtree are removed.
Other entries and source text are verified. Obvious opaque references to
the form cause refusal; calls in VBA source are not automatically rewritten.
Re-export the new project and compile in a disposable copy using the actual
VBA host. See direct FRM/FRX insertion below; renaming is not supported.


## Add a form from a compatible donor (0.4.4-alpha.1)

```powershell
vba-builder.exe add-form Target.swp Donor.swp Dialog WithDialog.swp
```

The command imports an existing writable UserForm from a standalone VBA
container, with its exact name, designer storage, nested resources, code and
module record. The original source and destination templates remain unchanged.
Both projects must have matching code pages, platform records and **byte-identical**
reference records; the importer never invents or merges library references.
The donor form requires canonical ASCII identity records, the same display
and stream name, and a supported internal VBFrame and root designer class.
The output is verified against the donor's full designer snapshot and the
target's remaining sources and streams. Timestamps and CFB sector layout
are not copied. The donor's other modules and workspace are not imported.

To apply a matching native-style FRM/FRX pair to the newly imported form:

```powershell
vba-builder.exe replace-vbe-form WithDialog.swp Dialog Dialog.vbe/Dialog.frm Dialog.vbe/Dialog.frx Final.swp
```

That second step has the same topology and code-page restrictions as
existing-form replacement. See the next section for direct FRM/FRX insertion. Automatic reference merging and form renaming remain future work.
Runtime dependencies, event compatibility and compilation are not validated;
test a disposable copy using the actual host.


## Direct FRM/FRX insertion (0.4.5-alpha.1)

```powershell
vba-builder.exe inspect Target.swp
vba-builder.exe add-vbe-form Target.swp Dialog.frm Dialog.frx 1251 Result.swp
```

Choose the explicit code page based on the source pair and target project.
They must agree; the importer does not transcode opaque control resources.
A second SWP donor and a pre-existing form are not required. The target must
already contain a Microsoft Forms REFERENCECONTROL record, detected using the
documented OriginalTypeLib GUID rather than searching arbitrary strings.
The original reference records are preserved; the importer never fabricates
an extended type-library path or merges references. Inspect reports whether
this record is present, not whether the library is actually installed.

The supported adjacent pair must have matching portable ASCII filenames and
internal form identity, the known FRX wrapper/geometry and required streams.
Insertion copies logical CFB storage/stream metadata and bytes from FRX;
it creates the VBA module record and internal VBFrame, removing the external
OleObjectBlob path. TypeInfoVer is initialized to zero, its documented default,
because the source pair does not contain this save counter. Physical CFB
allocation and timestamps are not preserved. The new code and frame streams
have default state bits. The source pair and template remain unchanged.

References:
[MS-OVBA designer information](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/76ecef26-5e1c-4729-8074-c76584e25b6b),
[TypeInfoVer](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/92534334-b0fd-43a7-9447-a83d5de52229),
[REFERENCECONTROL](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/d64485fa-8562-4726-9c5e-11e8f01a81c0),
[Forms reference example](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/5552ca88-b611-415f-910a-11d47b5a0737).

This remains an experimental serializer. It does not interpret control
payloads, validate dependencies or compile VBA. Test in a disposable copy
inside the native host before production use.

## Expanded flat-form Toolbox

Twelve built-in types can be inserted into a structurally verified flat UserForm:
Label, CommandButton, TextBox, ComboBox, CheckBox, ListBox, OptionButton and
ToggleButton, Image, ScrollBar, SpinButton and TabStrip. ListBox, OptionButton and ToggleButton use the documented MorphData display styles (2, 5,
6) and explicit dimensions. OptionButton and ToggleButton support caption
editing; ListBox items and selected values are not currently edited by the
designer. This does not add native event execution or guarantee host acceptance.
Image, ScrollBar and SpinButton insertion is limited to default records with explicit size;
non-default records are read-only and picture/range/appearance editing is unavailable.
TabStrip insertion generates two persisted tabs with names and caption arrays. Frame and MultiPage are now readable in the designer from verified nested CFB storage IDs and CLSIDs, including child controls and MultiPage page order from the x stream. Container insertion and nested writes remain disabled until topology-changing replacement is implemented. See [MS-OFORMS MorphData](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oforms/9fec5ae1-a087-4dc0-b755-f56e0fc5ccbf)
and [fmDisplayStyle](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oforms/ab2e4c6e-32b7-4c6a-bc5c-bd5be9d92e81).

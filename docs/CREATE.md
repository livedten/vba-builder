# Template-free raw VBA creation (experimental)

The create-project command creates a new host-neutral CFB vbaProject.bin using
the version-independent structures described in
[MS-OVBA](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/)
and [MS-CFB](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/).
This command is not a VBA compiler or Office document generator. A separate experimental create-swp command uses the same manifest and creates the observed APC envelope (see WORKFLOWS.md).
A structurally readable file is not proof of native VBE compatibility.

## Example

```text
examples/create/
  project.toml
  modules/
    Main.bas
    Settings.cls
```

```sh
vba-builder create-project examples/create/project.toml vbaProject.bin
vba-builder inspect vbaProject.bin
vba-builder validate vbaProject.bin
```

Supply a unique canonical nonzero GUID without braces as project_id. The
example ID is for demonstration only. Schema version 1 fixes the system kind
to Win64 and the LCID to 0x409. The code page is explicit; sources are UTF-8
(with optional BOM), normalized to CRLF and converted losslessly. Module
filenames are derived from the exact declared names and kind, with no arbitrary
paths. Names are restricted to portable ASCII identifiers; names must be
unique ignoring case. The first BAS line must be the exact VB_Name attribute;
CLS files must use the supported conventional VBE class envelope and attributes.

Optional registered type library references may be specified explicitly:

```toml
[[references]]
name = "ExampleLibrary"
guid = "87654321-cba9-4fed-8321-fedcba987654"
major = 10
minor = 11
lcid = 1033
path = 'C:\Synthetic\Example.tlb'
description = "Example"
```

The example reference is fictional; replace its values with a real installed
type library or omit it. Numbers in TOML are numeric major/minor/LCID values;
the writer encodes the LIBID fields in hexadecimal as specified. References
are serialized, not resolved or installed. No default host references are
inferred. A reference-free project is only a structural experiment; it need
not compile or open in a real VBE. Project/Control references are not supported
by this creation command. In particular it cannot create UserForms or
host document modules from scratch.

## Verification and limits

The writer produces PROJECT, PROJECTwm, VBA/dir, VBA/_VBA_PROJECT, and one
compressed code stream per component. It emits new unlocked project metadata;
never modifies protection of an existing project. There is no performance
cache or compiled VBA. Before exclusive output creation it checks every
stream and reparses the metadata and exact source text. Unsupported schema,
identities, encodings, symlinks in the source layout and existing output
files are refused. Only a .bin output filename is accepted.

Separate create-swp output is experimental; a raw binary produced with create-project must not be renamed to .swp and treated as a working macro. Real SOLIDWORKS and Office VBE acceptance remains pending.

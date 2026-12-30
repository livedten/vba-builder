# Format notes

Primary specifications:

- [MS-CFB](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/)
- [MS-OVBA](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/)
- [MS-OFORMS](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oforms/)

For an input CFB container, locate a single VBA/dir stream, decompress it, read the project code page and module directory, and use each declared stream name and MODULEOFFSET to decode source. Use PROJECT declarations for component classification. Never search arbitrary bytes for a guessed source offset. Never execute a macro.

For future writing, distinguish source serialization, version-dependent performance cache invalidation, designer resources, reference integrity, signatures and host-specific metadata. Offline serialization is not proof of successful compilation or runnable host behavior.


## Template-based write

MS-OVBA stores a version-dependent cache prefix in each module stream. For changed-source and structural operations, the writer strips these prefixes, patches MODULEOFFSET records to zero using offsets recorded by the directory parser, and rewrites the compressed dir stream. It also normalizes the [PROJECTCOOKIE](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/5fc0e8fc-58f2-4fe1-ac9a-60268ad8740d) and [MODULECOOKIE](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/33985000-8401-4566-8d17-f53dcda45030) records to 0xFFFF as required on write. It writes the seven-byte _VBA_PROJECT header with version 0xFFFF and removes recognized __SRP_ cache streams. Unchanged source keeps its original compressed bytes. An entirely unchanged code-only template build instead preserves the complete original artifact, including caches and allocation. Changed code is re-encoded in the project code page with CRLF line endings; a read-after-write verification checks every source and every remaining non-code stream.

References and host-specific streams are preserved. The writer rejects nonzero or malformed project protection states and signature-like streams, except for an observed ten-byte empty APC signature marker at its exact expected path, which is retained unchanged. That marker handling is empirical, not a digital signature validation or a guarantee of host acceptance. No password, signature, or host security policy is changed.

The compressor writes full raw chunks if compression expands them too much. An incompressible final partial chunk that cannot fit is rejected rather than padded and silently changing the source.


## Standard-module and ordinary-class set editing

The writer records the exact range of every parsed MODULE record and the MODULES count field. Adding a standard module writes MODULENAME, MODULENAMEUNICODE, MODULESTREAMNAME and remaining mandatory records; rename replaces the name records while retaining the rest; removal drops only the target record and stream. All operations start from the cache-invalidated template serializer.

PROJECT module declarations and relevant Workspace entries are edited without altering unrelated text. PROJECTwm is a null-terminated MBCS/UTF-16 name map. MS-OVBA specifies dir order; some observed APC templates instead follow PROJECT declaration order. The experimental writer accepts this native variant only when the identity sets are identical and the original name-map bytes exactly match one known ordering. It preserves the original per-stream order rather than normalizing it. Actual host acceptance of this variant is unverified.

Ordinary classes use the procedural/class directory record appropriate to their component type and PROJECT Class declarations. Conventional class file envelopes are stripped before source serialization; the class attributes remain in the source. Designer-backed classes and unsupported structural class flags are rejected. The manifest binds component identities, paths, encoding and the SHA-256 of the entire template.

# Format notes

Primary specifications:

- [MS-CFB](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cfb/)
- [MS-OVBA](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-ovba/)
- [MS-OFORMS](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-oforms/)

For an input CFB container, locate a single VBA/dir stream, decompress it, read the project code page and module directory, and use each declared stream name and MODULEOFFSET to decode source. Use PROJECT declarations for component classification. Never search arbitrary bytes for a guessed source offset. Never execute a macro.

For future writing, distinguish source serialization, version-dependent performance cache invalidation, designer resources, reference integrity, signatures and host-specific metadata. Offline serialization is not proof of successful compilation or runnable host behavior.

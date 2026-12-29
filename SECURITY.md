# Security

This alpha reads and serializes potentially untrusted binary files but does not execute VBA. It imposes resource limits, rejects unsupported/malformed data where detected, and creates new output files exclusively and writes exports only to a newly created directory. An interrupted or failed write may leave a partial export directory; remove it only after review. Rebuilding refuses protection states other than unprotected, unrecognized signature streams, and unsafe module identity changes. Dedicated structural commands accept writable standard modules and supported ordinary classes only and conservatively refuse obvious name references in opaque host streams. A known empty APC signature marker is preserved, not modified. The tool does not remove passwords, sign macros or weaken host security. Do not treat structural validation as malware detection or a guarantee of safe macro execution.

Report vulnerabilities privately through GitHub's private vulnerability reporting feature if available, or contact the maintainer without disclosing sensitive samples publicly.

Manifest builds require the exact template SHA-256 and expected component mapping. Symlinked source entries and unexpected files in component directories are rejected. A manifest is not a digital signature or provenance certificate.

Designer snapshots use generated numeric filenames, not untrusted CFB entry names. Verification treats payloads as opaque data and does not execute controls or macros.

Experimental FRM/FRX validation supports only conventional Microsoft Forms pairs and does not interpret opaque control payloads. Treat untrusted exported VBA and ActiveX controls as potentially unsafe; do not run them based solely on structural checks.

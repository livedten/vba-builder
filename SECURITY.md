# Security

This alpha reads potentially untrusted binary files but does not execute VBA. It imposes resource limits, rejects unsupported/malformed data where detected, and writes exports only to a newly created directory. An interrupted or failed write may leave a partial export directory; remove it only after review. Do not treat structural validation as malware detection or a guarantee of safe macro execution.

Report vulnerabilities privately through GitHub's private vulnerability reporting feature if available, or contact the maintainer without disclosing sensitive samples publicly.

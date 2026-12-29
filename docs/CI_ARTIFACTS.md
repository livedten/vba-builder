# CI package artifacts

The CI matrix builds the native CLI on Windows, Linux and macOS, runs Rust formatting, tests and Clippy before packaging, and checks the executable version. Each successful job uploads an archive with a version and actual Rust host target in its filename. macOS/Linux packages use tar.gz to retain executable permissions; Windows uses ZIP. An existing Windows x64 artifact remains available for compatibility.

Each package contains the executable, MIT license, third-party notices, README and build information with the commit, target, compiler and executable SHA-256. The accompanying SHA256SUMS.txt hashes the archive, not just the executable. The packager reopens and verifies the archive before upload. Normalized archive metadata reduces unnecessary variation; this is **not a proof of reproducible compiler output or an authentic signature**.

To use an alpha artifact, open the repository's Actions tab, select a successful CI run for develop and download the package for your operating system and CPU architecture. GitHub Actions may initially deliver an outer ZIP containing the actual package and checksum.

Verify in PowerShell:

```powershell
Get-FileHash .\vba-builder-<version>-<target>.zip -Algorithm SHA256
```

On Linux:

```sh
sha256sum -c SHA256SUMS.txt
```

On macOS:

```sh
shasum -a 256 -c SHA256SUMS.txt
```

Compare the Windows result with SHA256SUMS.txt before extracting. Use a matching architecture, and run the binary's --version and --help commands. Do not execute unknown macros based on structural validation alone.

CI artifacts are temporary development builds, not GitHub releases. Native VBA-host acceptance and the stable v1.0.0 release are separate gates, tracked in issue #3.

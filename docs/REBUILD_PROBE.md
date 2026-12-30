# Differential SWP probe (local, experimental)

Open and compile only copies of a known-good, reviewed macro. Never run any
unknown production code. No host is launched automatically. Do not lower
macro security settings. The input file is unchanged.

    vba-builder make-rebuild-probe Original.swp Probe
    vba-builder check-rebuild-probe Probe

In the newly generated folder, retain the four exact artifacts and probe.toml.
If the host saves or changes a file, use a separate disposable copy of that
artifact for opening and compiling; keep the input used for the hash check.

| File | Changed variable |
|---|---|
| 01-exact-copy.swp | None: identical bytes, known-good control |
| 02-identical-streams.swp | Rewrites original module/dir/project-cache stream bytes, retaining all logical content and caches |
| 03-reset-caches.swp | Normal rebuilder cache invalidation and metadata normalization, no code changes |
| 04-comment-edit.swp | Same normal rebuild, plus a harmless trailing comment in an existing standard module |

The CFB-only control may be byte-identical; if so it does not independently
test changed CFB allocation. Otherwise its logical content is verified equal.
If control 1 fails, investigate host/file path/trust prerequisites first.
If 1 passes and 2 fails, investigate container serialization. If 1 and 2 pass
but 3 fails, investigate cache/metadata invalidation or interactions with the
host envelope. If 1–3 pass and 4 fails, investigate changed-source serialization.
These are hypotheses for investigation, not proof of an exact cause.
Each case must be opened through the host's normal macro editor command.
Use Debug > Compile, not Run. Do not save over the input. Record the observed
result and any error. In probe.toml enter the host/version and set each open
and compile field to "pass", "fail" or "not-run"; evidence is a short factual
observation. Compile must remain not-run if opening fails.

check-rebuild-probe checks the four artifact hashes and report consistency and
identifies the first failure preceded by passes. It cannot verify that manual
testing took place. Even four passes do not certify runtime compatibility or
a stable release. The generated folder contains copies of the input macro,
including private code and data: keep it local.

# Roadmap

| Milestone | Scope | Acceptance gate |
|---|---|---|
| 0.1 (alpha implemented) | Read-only CFB/OVBA reader, metadata, source extraction | Synthetic tests and private local fixtures |
| 0.2 (experimental implementation) | MS-OVBA compressor and template-based source replacement | Round-trip tests, no stale performance caches, actual host opens and runs |
| 0.3 (module/class alpha) | Add/rename/remove standard modules and ordinary classes; conventional class files and template-bound manifest | Project metadata consistency and host validation |
| 0.4 (experimental form transfer, pair insertion/replacement and deletion) | UserForm designer snapshots and native-style FRM/FRX export/replacement with identical resource topology; verified designer subtree deletion; donor-based insertion (matching references); direct pair insertion with existing Microsoft Forms reference; reference insertion pending | Designer and binary-resource round trips in VBE |
| 0.5 (raw project creation alpha; SWP envelope pending) | Template-free raw MS-OVBA CFB from BAS/CLS with explicit registered references; next: experimental APC/SWP envelope, then form/control references | Real SOLIDWORKS 2023+ x64 test on a clean Windows machine |
| 0.6 | Office ZIP adapters and references | Independent verified fixtures for each host |
| 0.9 | Batch tools, cross-platform CLI, GUI | Reproducible releases, documented limitations |
| 1.0 | Stable release | Host compatibility matrix, regression tests, no known critical defects |

Access and AutoCAD are research targets, not promised support.

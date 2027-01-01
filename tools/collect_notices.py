"""Collect actual locked crate notices for an archive's target (no network calls of our own)."""
from pathlib import Path
import json
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def notices(target: str) -> bytes:
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target
    ], cwd=ROOT, encoding="utf-8"))
    resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
    blocks = ["Third-party notices for the locked target " + target + ".\n"
              "Crates and bundled font resources retain their own licenses.\n"]
    for pkg in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
        if pkg["id"] not in resolved or pkg["source"] is None:
            continue
        root = Path(pkg["manifest_path"]).parent
        patterns = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "OFL", "UNLICENSE", "COPYRIGHT", "UFL")
        paths = {f for f in root.rglob("*") if f.is_file() and
                 f.name.upper().startswith(patterns) and f.stat().st_size <= 2_000_000}
        # Bundled epaint fonts have font-specific notice filenames.
        if pkg["name"] == "epaint_default_fonts":
            paths.update((root / "fonts").glob("*.txt"))
        if pkg.get("license_file"):
            license_path = root / pkg["license_file"]
            if license_path.is_file():
                paths.add(license_path)
        blocks.append(f"\n===== {pkg['name']}-{pkg['version']} ({pkg.get('license') or 'see license file'}) =====\n"
                      f"Source: {pkg['source']}\n")
        for f in sorted(paths):
            try:
                value = f.read_text(encoding="utf-8")
            except UnicodeError:
                continue
            blocks.append(f"\n--- {f.relative_to(root)} ---\n{value}\n")
    return "\n".join(blocks).encode("utf-8")


if __name__ == "__main__":
    Path(sys.argv[2]).write_bytes(notices(sys.argv[1]))

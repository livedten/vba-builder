"""Package the locally built native CLI; standard-library only, Python 3.12."""
import gzip
import hashlib
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tomllib
import zipfile
from collect_notices import notices
from platform_assets import linux_assets, mac_bundle


ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def command(*args: str) -> str:
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def archive_bytes(files, windows: bool) -> bytes:
    """Stable archive bytes for the same payload and compression implementation."""
    raw = io.BytesIO()
    if windows:
        with zipfile.ZipFile(raw, "w", compression=zipfile.ZIP_DEFLATED) as out:
            for path, (data, mode) in sorted(files.items()):
                entry = zipfile.ZipInfo(path, (1980, 1, 1, 0, 0, 0))
                entry.create_system = 3
                entry.external_attr = (0o100000 | mode) << 16
                entry.compress_type = zipfile.ZIP_DEFLATED
                out.writestr(entry, data)
    else:
        with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as compressed, tarfile.open(fileobj=compressed, mode="w") as out:
            for path, (data, mode) in sorted(files.items()):
                entry = tarfile.TarInfo(path)
                entry.size = len(data)
                entry.mode = mode
                entry.mtime = 0
                out.addfile(entry, io.BytesIO(data))
    return raw.getvalue()


def package() -> None:
    subprocess.check_call([sys.executable, "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py"], cwd=ROOT)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))[
        "workspace"
    ]["package"]["version"]
    compiler = command("rustc", "-vV")
    target = next(line[6:] for line in compiler.splitlines() if line.startswith("host: "))
    if not re.fullmatch(r"[a-zA-Z0-9._-]+", target) or not re.fullmatch(
        r"[0-9A-Za-z.+-]+", version
    ):
        raise ValueError("unexpected version or target")
    windows = "windows" in target
    name = "vba-builder.exe" if windows else "vba-builder"
    executable = ROOT / "target" / "release" / name
    # Smoke-check the actual executable, without loading or running any macro.
    if command(str(executable), "--version") != f"vba-builder {version}":
        raise RuntimeError("binary version differs from Cargo.toml")
    binary = executable.read_bytes()
    # Independent in-memory reconstructions of the public example, both formats.
    for fmt in ("swp", "bin"):
        subprocess.check_call([str(executable), "verify-build", str(ROOT / "examples/create/project.toml"), fmt], cwd=ROOT)
    gui_name = "vba-builder-gui.exe" if windows else "vba-builder-gui"
    gui = (ROOT / "target/release" / gui_name).read_bytes()
    binary_hashes = f"Binary SHA-256: {sha(binary)}\n"
    binary_hashes += f"GUI SHA-256: {sha(gui)}\n"
    commit = os.environ.get("GITHUB_SHA") or command("git", "rev-parse", "HEAD")
    files = {
        name: (binary, 0o755),
        "LICENSE": ((ROOT / "LICENSE").read_bytes(), 0o644),
        "THIRD_PARTY_NOTICES.txt": (
            notices(target),
            0o644,
        ),
        "README.md": ((ROOT / "README.md").read_bytes(), 0o644),
        "README.ru.md": ((ROOT / "docs/README.ru.md").read_bytes(), 0o644),
        "CHANGELOG.md": ((ROOT / "CHANGELOG.md").read_bytes(), 0o644),
        "ROADMAP.md": ((ROOT / "docs/ROADMAP.md").read_bytes(), 0o644),
        "vba_builder_gui.py": ((ROOT / "tools/vba_builder_gui.py").read_bytes(), 0o644),
        "WORKFLOWS.md": ((ROOT / "docs/WORKFLOWS.md").read_bytes(), 0o644),
        "CREATE.md": ((ROOT / "docs/CREATE.md").read_bytes(), 0o644),
        "PROJECT.md": ((ROOT / "docs/PROJECT.md").read_bytes(), 0o644),
        "FORMS.md": ((ROOT / "docs/FORMS.md").read_bytes(), 0o644),
        "REBUILD_PROBE.md": ((ROOT / "docs/REBUILD_PROBE.md").read_bytes(), 0o644),
        "HOST_TEST.md": ((ROOT / "docs/HOST_TEST.md").read_bytes(), 0o644),
        "COMPATIBILITY.md": ((ROOT / "docs/COMPATIBILITY.md").read_bytes(), 0o644),
        "BUILD-INFO.txt": (
            (
                f"Version: {version}\nTarget: {target}\nCommit: {commit}\n"
                f"{binary_hashes}{compiler}\n"
                "CI artifact; native VBA-host compatibility is not established by this build.\n"
            ).encode("utf-8"),
            0o644,
        ),
    }
    files[gui_name] = (gui, 0o755)
    files["FOCUS.md"] = ((ROOT / "docs/FOCUS.md").read_bytes(), 0o644)
    files["AI.md"] = ((ROOT / "docs/AI.md").read_bytes(), 0o644)
    if "apple-darwin" in target:
        bundle = mac_bundle(version, binary, gui, files)
        files.update(bundle)
        # Execute the actual bundled GUI headlessly; the sibling CLI must be discovered inside the app.
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            for path, (data, mode) in bundle.items():
                output = Path(temp) / path
                output.parent.mkdir(parents=True, exist_ok=True)
                output.write_bytes(data)
                output.chmod(mode)
            app = Path(temp) / "VBA Builder.app/Contents"
            subprocess.check_call(["plutil", "-lint", str(app / "Info.plist")])
            subprocess.check_call([str(app / "MacOS/vba-builder-gui"), "--smoke-focus", "--smoke-manifest", str(ROOT / "examples/create/project.toml")])
    elif "linux" in target:
        files.update(linux_assets())
    DIST.mkdir(exist_ok=True)
    (DIST / "THIRD_PARTY_NOTICES.txt").write_bytes(files["THIRD_PARTY_NOTICES.txt"][0])
    suffix = "zip" if windows else "tar.gz"
    archive = DIST / f"vba-builder-{version}-{target}.{suffix}"
    payload = archive_bytes(files, windows)
    if archive_bytes(files, windows) != payload:
        raise RuntimeError("archive repeatability check failed")
    with archive.open("xb") as out:
        out.write(payload)
    if windows:
        with zipfile.ZipFile(archive) as check:
            if check.testzip() is not None or set(check.namelist()) != set(files):
                raise RuntimeError("ZIP verification failed")
            for path, (data, _) in files.items():
                if check.read(path) != data:
                    raise RuntimeError(f"ZIP entry differs: {path}")
    else:
        with tarfile.open(archive, "r:gz") as check:
            if set(check.getnames()) != set(files):
                raise RuntimeError("tar verification failed")
            for path, (data, mode) in files.items():
                entry = check.getmember(path)
                stream = check.extractfile(entry)
                if not entry.isfile() or entry.mode != mode or stream is None:
                    raise RuntimeError(f"tar entry metadata differs: {path}")
                with stream:
                    if stream.read() != data:
                        raise RuntimeError(f"tar entry differs: {path}")
    checksum = f"{sha(archive.read_bytes())}  {archive.name}\n"
    manifest = DIST / "SHA256SUMS.txt"
    with manifest.open("x", encoding="ascii", newline="\n") as out:
        out.write(checksum)
    if manifest.read_text(encoding="ascii") != checksum:
        raise RuntimeError("checksum manifest differs")
    print(checksum, end="")


if __name__ == "__main__":
    package()

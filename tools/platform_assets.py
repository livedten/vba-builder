"""Deterministic platform assets from checked-in Focus PNG assets."""
from pathlib import Path
import plistlib
import struct

ROOT = Path(__file__).resolve().parents[1]
SIZES = (16, 32, 48, 64, 128, 256, 512, 1024)


def png(size: int) -> bytes:
    if size not in SIZES:
        raise ValueError("unsupported icon size")
    return (ROOT / f"assets/icons/focus-{size}.png").read_bytes()


def icns() -> bytes:
    images = []
    for tag, size in ((b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)):
        image = png(size)
        images.append(tag + struct.pack(">I", len(image) + 8) + image)
    contents = b"".join(images)
    return b"icns" + struct.pack(">I", len(contents) + 8) + contents


def mac_bundle(version: str, cli: bytes, gui: bytes, documents: dict) -> dict:
    base = "VBA Builder.app/Contents/"
    numeric = version.split("-")[0]
    if len(numeric.split(".")) != 3 or not all(v.isdecimal() for v in numeric.split(".")):
        raise ValueError("invalid bundle version")
    plist = plistlib.dumps({"CFBundleDevelopmentRegion": "en", "CFBundleDisplayName": "VBA Builder",
                            "CFBundleName": "VBA Builder", "CFBundleExecutable": "vba-builder-gui",
                            "CFBundleIdentifier": "com.github.livedten.vba-builder",
                            "CFBundlePackageType": "APPL", "CFBundleInfoDictionaryVersion": "6.0",
                            "CFBundleShortVersionString": numeric, "CFBundleVersion": numeric,
                            "CFBundleIconFile": "VbaBuilder.icns", "NSHighResolutionCapable": True})
    result = {base + "Info.plist": (plist, 0o644),
              base + "MacOS/vba-builder-gui": (gui, 0o755),
              base + "MacOS/vba-builder": (cli, 0o755),
              base + "Resources/VbaBuilder.icns": (icns(), 0o644)}
    for name in ("LICENSE", "THIRD_PARTY_NOTICES.txt", "BUILD-INFO.txt"):
        result[base + "Resources/" + name] = documents[name]
    return result


def linux_assets() -> dict:
    desktop = ("[Desktop Entry]\nType=Application\nName=VBA Builder\n"
               "Comment=Inspect, export and rebuild VBA projects\n"
               "Comment[ru]=Просмотр, экспорт и сборка VBA-проектов\n"
               "Exec=vba-builder-gui\nIcon=vba-builder\nTerminal=false\nCategories=Development;Utility;\n")
    return {"desktop/vba-builder.desktop": (desktop.encode(), 0o644),
            "desktop/vba-builder.png": (png(256), 0o644)}

"""Check Focus PNG assets, platform icon containers, bundle paths and binary modes."""
import io
import plistlib
import struct
import tarfile
import unittest
import zlib
from package_ci import archive_bytes
from platform_assets import icns, linux_assets, mac_bundle, png


class PlatformAssetsTests(unittest.TestCase):
    def test_png_pixels_and_chunk_crcs(self):
        for size in (16, 32, 48, 64, 128, 256, 512, 1024):
            with self.subTest(size=size):
                data = png(size)
                self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
                pos, compressed = 8, b""
                while pos < len(data):
                    n, tag = struct.unpack_from(">I4s", data, pos)
                    body = data[pos+8:pos+8+n]
                    self.assertEqual(zlib.crc32(tag+body), struct.unpack_from(">I", data, pos+8+n)[0])
                    if tag == b"IHDR":
                        self.assertEqual(struct.unpack_from(">II", body), (size, size))
                        self.assertEqual(body[8:10], bytes((8, 6)))
                    if tag == b"IDAT":
                        compressed += body
                    pos += n + 12
                self.assertEqual(pos, len(data))
                raw = zlib.decompress(compressed)
                stride = size*4+1
                self.assertEqual(len(raw), stride * size)
                self.assertTrue(all(raw[y * stride] <= 4 for y in range(size)))

    def test_icns_sizes_and_determinism(self):
        data = icns()
        self.assertEqual(data, icns())
        self.assertEqual(struct.unpack_from(">4sI", data), (b"icns", len(data)))
        pos, sizes = 8, []
        while pos < len(data):
            tag, length = struct.unpack_from(">4sI", data, pos)
            self.assertTrue(tag.startswith(b"ic"))
            self.assertGreater(length, 8)
            img = data[pos+8:pos+length]
            self.assertEqual(img[:8], b"\x89PNG\r\n\x1a\n")
            width, height = struct.unpack_from(">II", img, 16)
            self.assertEqual(width, height)
            sizes.append(width)
            pos += length
        self.assertEqual(pos, len(data))
        self.assertEqual(sizes, [16, 32, 64, 128, 256, 512, 1024])

    def test_macos_app_tar_layout_and_permissions(self):
        docs = {name: (b"synthetic", 0o644) for name in ("LICENSE", "THIRD_PARTY_NOTICES.txt", "BUILD-INFO.txt")}
        bundle = mac_bundle("0.9.6-alpha.1", b"cli", b"gui", docs)
        base = "VBA Builder.app/Contents/"
        plist = plistlib.loads(bundle[base + "Info.plist"][0])
        self.assertEqual(plist["CFBundleExecutable"], "vba-builder-gui")
        self.assertEqual(plist["CFBundleShortVersionString"], "0.9.6")
        self.assertEqual(plist["CFBundleIconFile"], "VbaBuilder.icns")
        with tarfile.open(fileobj=io.BytesIO(archive_bytes(bundle, False)), mode="r:gz") as tar:
            for name, value in (("vba-builder", b"cli"), ("vba-builder-gui", b"gui")):
                path = base + "MacOS/" + name
                self.assertEqual(tar.getmember(path).mode, 0o755)
                self.assertEqual(tar.extractfile(path).read(), value)
            self.assertEqual(set(tar.getnames()), set(bundle))
        with self.assertRaises(ValueError):
            mac_bundle("not-a-version", b"cli", b"gui", docs)

    def test_linux_desktop_assets(self):
        files = linux_assets()
        desktop = files["desktop/vba-builder.desktop"][0].decode()
        self.assertIn("Exec=vba-builder-gui\n", desktop)
        self.assertIn("Icon=vba-builder\n", desktop)
        self.assertIn("Terminal=false\n", desktop)
        self.assertEqual(files["desktop/vba-builder.png"][0], png(256))

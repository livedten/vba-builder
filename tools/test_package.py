"""Regression checks for deterministic archive envelopes, independent of compiler."""
import io
import tarfile
import unittest
import zipfile
from package_ci import archive_bytes


class PackageTests(unittest.TestCase):
    def test_repeatable_archives_and_payload(self):
        files = {"b.txt": (b"example", 0o644), "a.exe": (b"synthetic", 0o755)}
        for windows in (True, False):
            with self.subTest(windows=windows):
                first = archive_bytes(files, windows)
                self.assertEqual(first, archive_bytes(dict(reversed(list(files.items()))), windows))
                if windows:
                    with zipfile.ZipFile(io.BytesIO(first)) as z:
                        self.assertEqual(z.namelist(), sorted(files))
                        self.assertEqual(z.read("a.exe"), b"synthetic")
                        self.assertEqual(z.getinfo("a.exe").external_attr >> 16 & 0o777, 0o755)
                else:
                    with tarfile.open(fileobj=io.BytesIO(first), mode="r:gz") as t:
                        self.assertEqual(t.getnames(), sorted(files))
                        self.assertEqual(t.getmember("a.exe").mode, 0o755)
                        self.assertEqual(t.extractfile("a.exe").read(), b"synthetic")

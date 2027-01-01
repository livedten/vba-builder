"""Regression tests for UTF-8 subprocess output on non-UTF-8 locales."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from collect_notices import notices
from package_ci import command


class Utf8OutputTests(unittest.TestCase):
    def test_metadata_uses_utf8_not_windows_ansi(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "LICENSE").write_text("Лицензия Ё", encoding="utf-8")
            metadata = {
                "resolve": {"nodes": [{"id": "synthetic"}]},
                "packages": [{
                    "id": "synthetic", "name": "synthetic", "version": "1.0.0",
                    "source": "registry+synthetic", "license": "MIT",
                    "manifest_path": str(root / "Cargo.toml"),
                    "description": "UTF-8 metadata: Ё"
                }]
            }
            payload = json.dumps(metadata, ensure_ascii=False).encode("utf-8")
            # U+0401 contains byte 0x81 in UTF-8, undefined in Windows CP1252.
            self.assertIn(b"\x81", payload)

            def output(*args, **kwargs):
                encoding = kwargs.get("encoding", "cp1252")
                return payload.decode(encoding) if kwargs.get("text") or kwargs.get("encoding") else payload

            with patch("collect_notices.subprocess.check_output", side_effect=output) as mock:
                result = notices("x86_64-pc-windows-msvc").decode("utf-8")
                self.assertEqual(mock.call_args.kwargs.get("encoding"), "utf-8")
            self.assertIn("synthetic-1.0.0", result)
            self.assertIn("Лицензия Ё", result)

    def test_package_command_uses_utf8(self):
        with patch("package_ci.subprocess.check_output", return_value="Ё\n") as mock:
            self.assertEqual(command("synthetic"), "Ё")
            self.assertEqual(mock.call_args.kwargs.get("encoding"), "utf-8")


if __name__ == "__main__":
    unittest.main()

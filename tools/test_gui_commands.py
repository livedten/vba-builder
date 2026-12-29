import unittest
from pathlib import Path
from vba_builder_gui import OPERATIONS, command


class GuiCommandTests(unittest.TestCase):
    def test_allowed_operations(self):
        for name, (verb, fields) in OPERATIONS.items():
            values = [f"value {i}" for i in range(len(fields))]
            self.assertEqual(command(Path("vba-builder"), name, values), ["vba-builder", verb, *values])

    def test_argument_validation(self):
        with self.assertRaises(ValueError):
            command("vba-builder", "Validate VBA", [""])
        with self.assertRaises(ValueError):
            command("vba-builder", "Validate VBA", [])
        with self.assertRaises(KeyError):
            command("vba-builder", "run-macro", ["file.swp"])

    def test_metacharacters_are_literal_arguments(self):
        value = "file; echo something ${literal}.swp"
        self.assertEqual(command("vba-builder", "Inspect VBA", [value])[-1], value)


if __name__ == "__main__":
    unittest.main()

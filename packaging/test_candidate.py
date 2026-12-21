"""Run with python -m unittest discover -s packaging."""
import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path

from verify_candidate import verify


class CandidateTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.exe = self.root / "GeoDeck-1.0.1-windows-x64.exe"
        self.archive = self.exe.with_suffix(".zip")
        self.exe.write_bytes(b"fixture")
        self.package(b"fixture")

    def package(self, content):
        with zipfile.ZipFile(self.archive, "w") as out:
            out.writestr("GeoDeck.exe", content)
        lines = []
        for path in (self.exe, self.archive):
            line = hashlib.sha256(path.read_bytes()).hexdigest() + "  " + path.name
            lines.append(line)
            (self.root / (path.name + ".sha256")).write_text(line)
        (self.root / "SHA256SUMS.txt").write_text("\n".join(lines))

    def test_valid(self):
        verify(self.root, "1.0.1")

    def test_wrong_sidecar(self):
        (self.root / (self.exe.name + ".sha256")).write_text("incorrect")
        with self.assertRaisesRegex(ValueError, "sidecar"):
            verify(self.root, "1.0.1")

    def test_different_executable_with_valid_hashes(self):
        self.package(b"changed")
        with self.assertRaisesRegex(ValueError, "differs"):
            verify(self.root, "1.0.1")

    def test_extra_asset(self):
        (self.root / "extra.exe").touch()
        with self.assertRaisesRegex(ValueError, "artifact"):
            verify(self.root, "1.0.1")

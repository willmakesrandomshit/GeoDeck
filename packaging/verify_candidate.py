"""Verify a Windows candidate directory before upload and after download."""
import hashlib
from pathlib import Path
import re
import sys
import zipfile


def verify(root, version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Invalid stable version")
    base = f"GeoDeck-{version}-windows-x64"
    exe, archive = base + ".exe", base + ".zip"
    expected = {exe, archive, exe + ".sha256", archive + ".sha256", "SHA256SUMS.txt"}
    if {p.name for p in root.iterdir()} != expected:
        raise ValueError("Unexpected or missing artifact")
    lines = []
    for name in (exe, archive):
        path = root / name
        if not 0 < path.stat().st_size <= 512 * 1024**2:
            raise ValueError(f"Invalid size for {name}")
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        line = f"{digest}  {name}"
        if (root / (name + ".sha256")).read_text("utf-8").splitlines() != [line]:
            raise ValueError(f"Incorrect sidecar for {name}")
        lines.append(line)
    if (root / "SHA256SUMS.txt").read_text("utf-8").splitlines() != lines:
        raise ValueError("Incorrect aggregate checksums")
    with zipfile.ZipFile(root / archive) as bundle:
        if bundle.namelist() != ["GeoDeck.exe"]:
            raise ValueError("Unexpected ZIP contents")
        if bundle.getinfo("GeoDeck.exe").file_size != (root / exe).stat().st_size:
            raise ValueError("ZIP executable size mismatch")
        with bundle.open("GeoDeck.exe") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != lines[0][:64]:
                raise ValueError("ZIP executable differs")
    print(*lines, sep="\n")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), sys.argv[2])

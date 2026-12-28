"""Optional cross-platform check. Only this test needs Docker and the upstream Linux executable."""
import argparse
import array
import math
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import wave
import zipfile

from bench import inputs

IMAGE = "python:3.12-slim@sha256:df5f432ededef71dda688441d1e57f631b2427541ac6cce5cf65da41745d3f76"


def fixture(root, folder):
    (root / "subdir").mkdir(parents=True)
    (root / "empty dir").mkdir()
    (root / "empty").touch()
    (root / "subdir" / "Résumé 🐞.txt").write_bytes(b"hello Apple Silicon\n")
    for name, data in inputs(folder, False):
        if name == "python.bin":
            (root / "Source sample.tar").write_bytes(data[:2 << 20])
        if name == "mixed.bin":
            (root / "subdir" / "bytes.bin").write_bytes(data)
    with zipfile.ZipFile(root / "deflated.zip", "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("nested.dat", (root / "Source sample.tar").read_bytes())
    with wave.open(str(root / "test signal.wav"), "wb") as w:
        w.setparams((1, 2, 44100, 0, "NONE", ""))
        w.writeframes(array.array("h", (int(9000 * math.sin(.081 * i)) for i in range(250000))).tobytes())
    for item in [*root.rglob("*"), root]:
        os.utime(item, (1700000000, 1700000000))


def tree(root):
    return {path.relative_to(root): None if path.is_dir() else path.read_bytes() for path in root.rglob("*")}


def payload(archive):
    data = archive.read_bytes()
    end = struct.unpack_from("<Q", data, 16)[0]
    if not 64 < end < len(data):
        raise ValueError(f"Bad index position in {archive.name}")
    return data[64:end]


def check(work, opts):
    engines = {
        "mac": [opts.furl.resolve(strict=True)],
        "linux": ["docker", "run", "--rm", "--platform", "linux/amd64", "--network", "none",
                  "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
                  "-v", f"{opts.linux.resolve(strict=True)}:/tools/furl:ro", "-v", f"{work}:/work",
                  "-w", "/work", IMAGE, "/tools/furl"],
    }
    source = "test input"
    fixture(work / source, opts.folder)
    expected = tree(work / source)
    for level in [1, 2, 3]:
        blocks = {}
        for writer, reader in [("mac", "linux"), ("linux", "mac")]:
            archive = f"{writer}-{level}.furl"
            out = f"{writer}-to-{reader}-{level}"
            for cmd in [engines[writer] + ["a", archive, source, f"-{level}"],
                        engines[reader] + ["t", archive], engines[reader] + ["x", archive, "-o", out]]:
                subprocess.run(cmd, check=True, cwd=work, timeout=120, stdin=subprocess.DEVNULL)
            if tree(work / out / source) != expected:
                raise RuntimeError(f"Content mismatch at {out}")
            blocks[writer] = payload(work / archive)
        if blocks["mac"] != blocks["linux"]:
            raise RuntimeError(f"Different compressed payloads at level {level}")
        print(f"Level {level} passed in both directions. Identical compressed payloads.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="directory with the two benchmark downloads")
    parser.add_argument("--linux", type=Path, required=True, help="official Linux Furl 1.5.5 x86-64 executable")
    parser.add_argument("--furl", type=Path, default=Path("target/release/furl"))
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp).resolve(), parser.parse_args())

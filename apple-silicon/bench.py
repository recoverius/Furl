"""Reproduce the native benchmarks using two downloaded, pinned inputs."""
import argparse
import csv
import hashlib
import lzma
from pathlib import Path
import statistics
import subprocess
import tempfile
import time
import zipfile


# 7-Zip calls -mx3 Fast, -mx1 Fastest, and -mx9 Ultra.
PRESETS = {"maximum": ("-3", "-mx9"), "balanced": ("-2", "-mx5"), "fast": ("-1", "-mx3")}
FURL_LEVELS = {pair[0] for pair in PRESETS.values()}


def checked(folder, name, expected):
    path = folder / name
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
        raise ValueError(f"Unexpected SHA-256 for {path}")
    return path


def inputs(folder, full):
    source = checked(folder, "py.tar.xz", "d984bcc57cd67caab26f7def42e523b1c015bbc5dc07836cf4f0b63fa159eb56")
    corpus = checked(folder, "silesia.zip", "0626e25f45c0ffb5dc801f13b7c82a3b75743ba07e3a71835a41e3d9f63c77af")
    if not full:
        with lzma.open(source) as stream:
            yield "python.bin", stream.read(32 << 20)
        yield "py.tar.xz", source.read_bytes()
    with zipfile.ZipFile(corpus) as z:
        if full:
            yield "silesia.bin", b"".join(z.read(n) for n in sorted(z.namelist()))
        else:
            yield "mixed.bin", b"".join(z.read(n)[:524288] for n in sorted(z.namelist()))


def elapsed(cwd, args):
    start = time.perf_counter()
    p = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, timeout=300)
    dt = time.perf_counter() - start
    if p.returncode:
        raise RuntimeError(f"{args} returned {p.returncode}: {p.stdout[-800:]!r}")
    return dt


def trial(name, data, preset, opts):
    with tempfile.TemporaryDirectory() as tmp:
        cwd = Path(tmp)
        (cwd / name).write_bytes(data)
        # Read the file once before packing, as in the original Mac comparison.
        original = (cwd / name).read_bytes()
        furl = preset in FURL_LEVELS
        exe = opts.furl if furl else opts.seven
        archive = "a.furl" if furl else "a.7z"
        pack = elapsed(cwd, [exe, "a", archive, name, preset])
        extract = elapsed(cwd, [exe, "x", archive] + (["-o", "out"] if furl else ["-oout"]))
        if (cwd / "out" / name).read_bytes() != original or original != data:
            raise RuntimeError(f"Byte mismatch: {name} {preset}")
        return (cwd / archive).stat().st_size, pack, extract


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="directory with py.tar.xz and silesia.zip")
    parser.add_argument("output", type=Path, help="new CSV file")
    parser.add_argument("--furl", type=Path, default=Path("target/release/furl"))
    parser.add_argument("--seven", type=Path, required=True)
    parser.add_argument("--full", action="store_true", help="use entire Silesia corpus instead of the three samples")
    parser.add_argument("--preset", choices=PRESETS, help="run only this pair of levels (default: all three)")
    opts = parser.parse_args()
    pairs = [PRESETS[opts.preset]] if opts.preset else PRESETS.values()
    modes = tuple(mode for pair in pairs for mode in pair)
    opts.furl = opts.furl.resolve(strict=True)
    opts.seven = opts.seven.resolve(strict=True)
    for exe in (opts.furl, opts.seven):
        if subprocess.check_output(["lipo", "-archs", exe], text=True).strip() != "arm64":
            raise ValueError(f"Expected a native arm64 executable: {exe}")
    with opts.output.open("x", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["Input", "Bytes", "Runtime", "Tool", "Trial", "Preset", "Archive bytes",
                         "Pack seconds", "Extract seconds", "Byte comparison"])
        for name, data in inputs(opts.folder, opts.full):
            results = {m: [] for m in modes}
            print(name, len(data), hashlib.sha256(data).hexdigest(), flush=True)
            for i in range(3):
                for preset in modes[::(-1)**i]:
                    row = trial(name, data, preset, opts)
                    results[preset].append(row)
                    tool = "Furl" if preset in FURL_LEVELS else "7-Zip"
                    size, pack, extract = row
                    writer.writerow([name, len(data), "macOS arm64", tool, i+1, preset, size,
                                     f"{pack:.6f}", f"{extract:.6f}", "OK"])
                    out.flush()
            for preset, rows in results.items():
                print(name, preset, *[statistics.median(c) for c in zip(*rows)], flush=True)


if __name__ == "__main__":
    main()

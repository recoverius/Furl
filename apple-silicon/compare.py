"""Interleave two native builds, compare payloads, and cross-extract every archive."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import resource
import shutil
import statistics
import subprocess
import tempfile
import time

from bench import checked, inputs
from interop import payload


def timed(folder, cmd):
    def cpu():
        usage = resource.getrusage(resource.RUSAGE_CHILDREN)
        return usage.ru_utime + usage.ru_stime

    before = cpu()
    start = time.perf_counter()
    proc = subprocess.run(cmd, cwd=folder, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    dt = time.perf_counter() - start
    used = cpu() - before
    if proc.returncode:
        raise RuntimeError(f"{cmd} failed ({proc.returncode}): {proc.stdout[-500:]!r}")
    return dt, used


def check_pair(paths):
    # The creation time and index checksum need not match between invocations.
    blocks = payload(paths[0])
    if blocks != payload(paths[1]):
        raise ValueError("Compressed payloads differ")
    return hashlib.sha256(blocks).hexdigest()


def take_turns(opts, binaries, cwd, name, data, level, writer):
    archives = [cwd / "a.furl", cwd / "b.furl"]
    # Updates inherit the original archive's creation time. Seed both with
    # the same empty member, replace it, and require complete byte equality.
    seed = cwd / "seed"
    seed.mkdir()
    (seed / name).touch()
    timed(seed, [binaries[0], "a", "empty.furl", name])
    for binary, path in zip(binaries, archives):
        shutil.copyfile(seed / "empty.furl", path)
        timed(cwd, [binary, "a", path.name, name, f"-{level}"])
    shutil.rmtree(seed)
    reference = check_pair(archives)
    if archives[0].read_bytes() != archives[1].read_bytes():
        raise ValueError(f"Fixed-metadata archives differ at {name} -{level}")
    fixed_size = archives[0].stat().st_size
    samples = []
    for trial in range(opts.rounds):
        order = (0, 1) if trial % 2 == 0 else (1, 0)
        times = [{}, {}]
        if trial < opts.packs:
            for i in order:
                archives[i].unlink(missing_ok=True)
                times[i]["pack"] = timed(cwd, [binaries[i], "a", archives[i].name, name, f"-{level}"])
            digest = check_pair(archives)
            if digest != reference:
                raise ValueError(f"Payload changed between trials at {name} -{level}")
            listings = [subprocess.check_output([binaries[0], "l", path], cwd=cwd).splitlines()[:-1]
                        for path in archives]
            if listings[0] != listings[1]:
                raise ValueError(f"Entry lists differ at {name} -{level}")
        for i in order:
            # Each decoder receives the other encoder's archive.
            other = archives[1-i].name
            times[i]["extract"] = timed(cwd, [binaries[i], "x", other, "-o", "out"])
            if (cwd / "out" / name).read_bytes() != data:
                raise ValueError(f"Extraction mismatch at {name} -{level}: {binaries[i]}")
            shutil.rmtree(cwd / "out")
        samples.append(times)
        for i in order:
            for operation, (wall, cpu) in times[i].items():
                own = archives[i]  # Size written by this build in the most recent packing round.
                writer.writerow([name, len(data), level, trial + 1, 1 + order.index(i), ("control", "candidate")[i],
                                 operation, f"{wall:.8f}", f"{cpu:.8f}", own.stat().st_size, fixed_size, reference])
    for operation in ("pack", "extract"):
        paired = [s for s in samples if operation in s[0]]
        values = [[s[i][operation][0] for s in paired] for i in (0, 1)]
        medians = [statistics.median(v) for v in values]
        print(f"{name} -{level} {operation}: {medians[0]:.4f} -> {medians[1]:.4f} s, "
              f"{100 * (1 - medians[1]/medians[0]):+.1f}% time saved, "
              f"{sum(x > y for x, y in zip(*values))}/{len(paired)} faster", flush=True)
    for archive in archives:
        archive.unlink()


def cases(opts):
    if opts.holdout:
        path = checked(opts.folder, "enwik8", "2b49720ec4d78c3c9fabaee6e4179a5e997302b3a70029f30f2d582218c024a8")
        yield path.name, path.read_bytes()
        return
    selected = set(opts.only or ())
    if not selected or selected - {"silesia.bin"}:
        for name, data in inputs(opts.folder, full=False):
            if not selected or name in selected:
                yield name, data
    if not selected or "silesia.bin" in selected:
        yield from inputs(opts.folder, full=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="directory with the pinned CPython and Silesia downloads")
    parser.add_argument("control", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("csv", type=Path, help="new trial log")
    parser.add_argument("--rounds", type=int, default=10, help="paired extractions")
    parser.add_argument("--packs", type=int, default=4, help="paired compressions")
    parser.add_argument("--levels", type=int, nargs="+", choices=(1, 2, 3), default=[1, 2, 3])
    select = parser.add_mutually_exclusive_group()
    select.add_argument("--holdout", action="store_true", help="use only the enwik8 validation corpus")
    select.add_argument("--only", nargs="+", choices=["python.bin", "py.tar.xz", "mixed.bin", "silesia.bin"])
    opts = parser.parse_args()
    if not 1 <= opts.packs <= opts.rounds:
        parser.error("require 1 <= packs <= rounds")
    binaries = [p.resolve(strict=True) for p in (opts.control, opts.candidate)]
    for binary in binaries:
        if subprocess.check_output(["lipo", "-archs", binary], text=True).strip() != "arm64":
            raise ValueError(f"Expected arm64: {binary}")
        print(binary.name, hashlib.sha256(binary.read_bytes()).hexdigest(), flush=True)
    with tempfile.TemporaryDirectory() as work, opts.csv.open("x", newline="") as out:
        cwd = Path(work)
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["input", "bytes", "level", "pair", "order", "build", "operation", "seconds",
                         "cpu_seconds", "archive_bytes", "fixed_bytes", "payload_sha256"])
        for binary in binaries:
            timed(cwd, [binary, "--version"])
        for name, data in cases(opts):
            path = cwd / name
            path.write_bytes(data)
            os.utime(path, (1700000000, 1700000000))
            for level in opts.levels:
                take_turns(opts, binaries, cwd, name, data, level, writer)
                out.flush()
            path.unlink()


if __name__ == "__main__":
    main()

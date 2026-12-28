# Furl 1.5.5 for Apple Silicon

This independent command-line port runs on Apple Silicon with macOS 14.4 or newer. It is based on [Furl v1.5.5](https://github.com/rockenrooster/Furl/tree/v1.5.5), commit `c1937db`. It uses the original Rust codecs and archive format. The executable runs directly on macOS and requires no Docker, Rosetta, or Rust installation.

## Use the executable

From the directory containing the native `furl` executable, run these in Terminal. Replace the example paths with your own. Choose a new archive name and an empty destination directory.

```sh
./furl a example.furl "/path/to/input folder" -3
./furl t example.furl
./furl x example.furl -o restored
```

`-2` is the balanced default, `-1` is fast and `-3` is maximum. `./furl l example.furl` lists the contents. A second `a` command with an existing archive updates it. Keep your originals until you have verified the restored files. This is an experimental local build with an ad hoc signature and no Apple notarization.

## What changed

- ARM64 NEON operations implement the lane order, saturation, rounding, checksums and bit operations used by the original codecs. A 256-bit value uses two 128-bit NEON registers. SHA-256 compression uses the project's existing RustCrypto dependency on ARM.
- Darwin virtual memory, thread waits, clocks, random bytes, file locks and positional I/O replace Linux-specific calls. macOS schedules workers across CPU clusters. Buffered reads and writes avoid the x86 signal handler required by the mapped-file backend.
- Filename comparisons assume case-insensitive, normalization-insensitive storage. A case-sensitive volume can therefore also receive numbered names for collisions. The Mac build normalizes names imported from other archive formats. It does not preserve Mac extended attributes, resource forks, ownership, ACLs or hard-link relationships. Use ordinary files for testing.
- This is the CLI only. Windows integration, GPU acceleration and external 7-Zip plugins are unavailable. Other formats depend on macOS library support. The benchmark uses the separate official 7-Zip binary.

## Build from this checkout

Use Xcode command line tools, Python 3 and a native Rust 1.96.0 toolchain. With rustup, run `rustup toolchain install 1.96.0 --profile minimal` once. From the repository root run

```sh
./apple-silicon/build.sh
./target/release/furl --help
```

The build script sets the minimum deployment target and selects the pinned Rust toolchain for that process only. The original Windows workspace target is unnecessary.

## Verify the port

From the repository root, with the same Rust toolchain, run

```sh
export RUSTUP_TOOLCHAIN=1.96.0 MACOSX_DEPLOYMENT_TARGET=14.4
python3 tools/benchlock.py --limit 480 -- cargo test --locked --profile sizes -p furl-engine -p furl-tests -p furl-cli --lib --test codecs --test cli -- --test-threads=2
python3 tools/benchlock.py --limit 600 -- cargo test --locked --profile sizes -p furl-tests --test archives -- released_archives groups_that_copy_from_others groups_that_others_need changes_when_groups_copy_from_others parts_of_an_archive a_folder_with_everything passwords files_that_are_packed_already without_mappings cancelling damage --test-threads=1
python3 tools/benchlock.py --limit 330 -- cargo test --locked --profile sizes -p furl-tests --test versions -- versions_in_small_groups nothing_is_copied_from_holes damage_is_found --test-threads=1
```

The Apple Silicon tests exercise NEON byte shuffles, sign masks, rounding and integer products. The Mac CLI test for colliding Unicode names imports both spellings from an archive because creating them on a default APFS disk would overwrite one before the test starts. Tests requiring mapped file faults are specific to the other backends.

## Repeat the benchmarks

Download [CPython 3.13.2](https://www.python.org/ftp/python/3.13.2/Python-3.13.2.tar.xz) as `py.tar.xz` and the [Silesia corpus](https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip) as `silesia.zip` into a working directory. Unpack [7-Zip 26.06 for macOS arm64](https://github.com/ip7z/7zip/releases/download/26.06/7z2606-mac.tar.xz) there as `7zz`. The script verifies both input digests, requires arm64 executables and creates a new CSV. It never writes to the downloads. In the repository root, replace the example input path below.

```sh
inputs="/path/to/downloads"
python3 tools/benchlock.py --limit 720 -- python3 apple-silicon/bench.py "$inputs" samples-new.csv --seven "$inputs/7zz"
python3 tools/benchlock.py --limit 1200 -- python3 apple-silicon/bench.py "$inputs" full-new.csv --seven "$inputs/7zz" --full
```

The optional interoperability test uses a local copy of the [official Linux x86-64 Furl 1.5.5](https://github.com/rockenrooster/Furl/releases/tag/v1.5.5) executable. It runs only the Linux reference program in Docker Desktop with container networking disabled. Docker may need to download the pinned base image on first use. Neither native benchmark uses Docker.

```sh
python3 tools/benchlock.py --limit 240 -- python3 apple-silicon/interop.py "$inputs" --linux /path/to/linux/furl
```

The fixture contains a 6 MiB mixed sample, source bytes, a DEFLATE-compressed ZIP, a generated PCM test signal, a Unicode name, a nested directory and empty entries. Each build tests and extracts archives created by the other at all three compression levels. The script compares the resulting directories and the compressed payload before the index. Platform metadata in the index can differ.

## Compare two native builds

The 7-Zip benchmark includes Fast (`-1` against `-mx3`), Balanced (`-2` against `-mx5`) and Maximum (`-3` against `-mx9`). Append `--preset fast`, `--preset balanced` or `--preset maximum` to either benchmark command to select one pair.

[Optimization measurements](OPTIMIZATION.md) compare Furl builds separately from 7-Zip. To repeat them, supply the two native executables and the public inputs described above. Run from the repository root with a fresh CSV path.

```sh
python3 tools/benchlock.py --limit 900 -- python3 apple-silicon/compare.py "$inputs" /path/to/control /path/to/candidate trial.csv
```

This runs all three presets. Use `--levels 1` to select Fast only. The optional `--holdout` test reads the 100 MB `enwik8` file from the input directory, extracted from the [enwik8 download](https://mattmahoney.net/dc/enwik8.zip). The harness checks the input digest. It aborts on a change in fixed-metadata archives, compressed payloads, listings or restored data.

## Checking large archives with repeated data

Run `./furl t "/path/to/archive.furl"` to decode and verify the checksums without writing extracted files. This measures verification, which includes decoding and checksum work. A full restore also writes files and metadata.

The reader reuses overlapping data from nearby groups of files when it cannot keep every repeated range in memory. The existing limit on retained bytes stays at one quarter of estimated available memory, between 256 MiB and 4 GiB. Working buffers, index data and temporary reads need additional RAM. The change applies when reading existing archives, including selective extraction. No repacking is required.

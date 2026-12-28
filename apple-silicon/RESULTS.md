# Furl and 7-Zip on Apple Silicon

Both executables ran natively on a 12-core M3 Pro with 18 GiB of RAM and macOS 26.4.1. Furl was the Apple Silicon port of 1.5.5 compiled with Rust 1.96.0 in the release profile. The official 7-Zip 26.06 arm64 executable produced .7z files. Each program chose its own default thread count.

For each of four inputs, I ran both programs at three presets, three times per preset. Fast was measured in a later session with the same original binaries. See [the separate optimization trials](OPTIMIZATION.md) for the later code changes. I alternated the order between runs and used fresh archive and extraction paths. The tables report medians, with MB equal to 1,000,000 bytes. Times include process startup and file I/O. Input preparation and verification were outside the timer. Files were in the operating system cache. These are elapsed times on one laptop. Memory and energy consumption were not measured.

Each run restored the file byte for byte. The CLI programs processed one input file at a time. Furl's index includes file metadata, so archive sizes can differ by a few bytes between fresh copies. The size comparison uses the 7-Zip output as the denominator.

[54 original-sample trials](native.csv) · [18 full-corpus trials](silesia.csv) · [Build and reproduction instructions](README.md)

## Fast compression

Furl `-1` and 7-Zip `-mx3` are the Fast presets. 7-Zip calls `-mx1` Fastest. The time ratio divides 7-Zip packing time by Furl packing time.

| Input | Furl MB | 7-Zip MB | Furl size vs 7-Zip | Furl pack | 7-Zip pack | Time ratio | Furl extract | 7-Zip extract |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| CPython source sample | 9.791 | 9.711 | 0.82% larger | 0.0470 s | 0.8606 s | 18.32× | 0.0285 s | 0.1086 s |
| Mixed sample | 2.213 | 2.349 | 5.80% smaller | 0.0385 s | 0.2566 s | 6.66× | 0.0141 s | 0.0597 s |
| CPython XZ file | 22.621 | 22.623 | 0.01% smaller | 0.0198 s | 2.5529 s | 128.86× | 0.0143 s | 0.0171 s |
| Full Silesia | 57.706 | 56.393 | 2.33% larger | 0.2848 s | 2.7677 s | 9.72× | 0.1811 s | 0.2890 s |

Fast produced larger files than 7-Zip Fast on the full corpus and the CPython sample. Neither tool reduced the size of the XZ file. Both added a small amount of overhead. The first Fast run on the CPython source sample took 0.440 s, compared with about 0.047 s in each subsequent run. All three are included.

## Maximum compression

Furl `-3` and 7-Zip `-mx9`. The time ratio divides 7-Zip compression time by Furl compression time.

| Input | Furl MB | 7-Zip MB | Smaller by | Furl pack | 7-Zip pack | Time ratio | Furl extract | 7-Zip extract |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| CPython source sample | 7.554 | 8.690 | 13.07% | 1.7325 s | 6.7724 s | 3.91× | 0.1511 s | 0.1958 s |
| Mixed sample | 1.751 | 2.166 | 19.14% | 0.2102 s | 0.4867 s | 2.32× | 0.0547 s | 0.0613 s |
| CPython XZ file | 22.375 | 22.623 | 1.10% | 0.1285 s | 0.7623 s | 5.93× | 0.0356 s | 0.0206 s |
| Full Silesia | 42.593 | 48.688 | 12.52% | 2.4812 s | 50.6729 s | 20.42× | 0.6178 s | 1.4697 s |

## Default compression

Furl `-2` and 7-Zip `-mx5`. The time ratio divides 7-Zip compression time by Furl compression time.

| Input | Furl MB | 7-Zip MB | Smaller by | Furl pack | 7-Zip pack | Time ratio | Furl extract | 7-Zip extract |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| CPython source sample | 7.798 | 8.777 | 11.15% | 1.3824 s | 5.9966 s | 4.34× | 0.1072 s | 0.1917 s |
| Mixed sample | 1.791 | 2.177 | 17.75% | 0.0985 s | 0.4201 s | 4.26× | 0.0577 s | 0.0615 s |
| CPython XZ file | 22.405 | 22.623 | 0.96% | 0.0839 s | 0.7359 s | 8.77× | 0.0364 s | 0.0202 s |
| Full Silesia | 48.065 | 49.597 | 3.09% | 0.5417 s | 23.3306 s | 43.07× | 0.4922 s | 0.9557 s |

## Comparison with the earlier Docker run

Median time to compress at Furl `-3` on the same laptop. The earlier Linux build ran under x86-64 translation. The two environments have different operating systems, thread scheduling and I/O paths. These ratios reflect the combined difference.

| Input | Linux in Docker | macOS arm64 | Time ratio |
|---|---:|---:|---:|
| CPython source sample | 10.3826 s | 1.7325 s | 5.99× |
| Mixed sample | 1.5930 s | 0.2102 s | 7.58× |
| CPython XZ file | 0.9864 s | 0.1285 s | 7.68× |

## Inputs

| Input | Bytes | Preparation |
|---|---:|---|
| CPython source sample | 33,554,432 | First 32 MiB of the uncompressed CPython 3.13.2 TAR stream |
| Mixed sample | 6,291,456 | First 512 KiB of each of the 12 Silesia files in alphabetical order |
| CPython XZ file | 22,621,108 | Complete CPython 3.13.2 source download in its original XZ compression |
| Full Silesia | 211,938,580 | All 12 files concatenated in alphabetical order without TAR headers |

The two Silesia inputs overlap, and both CPython inputs come from the same source. They represent different sizes and encodings of two public datasets. The upstream Windows benchmark uses a TAR wrapper around Silesia. Results from these runs cannot establish a universal speed ratio.

## Compatibility checks

The Mac build and the upstream Linux x86-64 build each extracted and verified the other's archives at levels 1, 2 and 3. The test covered nested folders, empty entries, Unicode names, binary content, a DEFLATE-compressed ZIP and a PCM test signal. For each level the compressed data between the 64-byte header and the archive index matched exactly. The complete files can differ in their metadata and index checksums.

The development checks covered 108 engine unit tests, 41 active codec tests, 17 CLI tests and 11 selected archive integration tests. They included all 24 released archive fixtures, frozen codecs, passwords and thread-count checks. The upstream fixture generator was ignored as intended. No Windows GUI, full fuzz campaign or real-drive tests were run.

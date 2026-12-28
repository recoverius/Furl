# Apple Silicon optimization trials

We compared native arm64 executables on a 12-core M3 Pro with 18 GiB of RAM and macOS 26.4.1. All builds used Furl 1.5.5, Rust 1.96 and release optimizations. [The 7-Zip comparison](RESULTS.md) is a separate benchmark of the original Mac port.

**Result.** Keep the two NEON changes. On full Silesia the combined build cut compression time by 4.2% at Fast, 3.2% at Balanced and 9.3% at Maximum. Extraction took 6.7%, 20.4% and 12.2% less time. The 100 MB enwik8 check showed smaller packing gains and similar extraction gains at Balanced and Maximum. Fast timings on small inputs varied. See [the full table](#both-changes-against-the-original-mac-executable) and [the longer Fast comparison](#fast-repeat).

Across the completed optimization runs, 848 timed packs and 1,388 timed extractions passed. For every one of the 15 input and preset combinations, all tested builds produced the same compressed payload. The comparison also required byte-identical complete archives when metadata was fixed. The [large-archive cache test](#deduplication-cache) ran separately.

## How to read the measurements

For each input and preset we ran the two builds in alternating order. Times in seconds are medians of whole CLI invocations, including startup and file I/O. MB uses decimal units. Each row shows the control first and the candidate second. Positive savings mean less elapsed time. The raw files include trial order and CPU seconds. Small changes in short runs can reflect background work and scheduling.

For each input and preset we started with two identical copies of an archive holding an empty file. Replacing the file preserves the archive creation timestamp. This lets the test require identical complete archives, including the index. Fresh packs use the real clock. Their compressed index can differ by a few bytes because it includes that timestamp. Fresh packs must match the fixed run's compressed payload and the other build's entry listing. Each build extracts the other build's archive and compares the output byte for byte with the input.

The archive size shown below is for matched metadata. In the CSV, `archive_bytes` records the size written by the named build at its most recent compression trial. Once compression trials finish, further extraction trials reuse the last pair of archives.

## Step 1. Find the first matching probability on ARM

**Kept.** The decoder needs only the first matching lane. Two NEON narrowing operations produce a single register with four bits per lane. Counting zero nibbles gives the lane index, including 16 if none match. All 65,536 comparison masks passed a dedicated test.

The [initial run](trials/neon.csv) compared a clean build of `274a9ec` with `b9c9b22` over four compression pairs and ten extraction pairs per row. Full Silesia extraction time fell by 20.9% at Balanced and 14.2% at Maximum. Both won all ten pairs. Fast results varied.

One apparent regression prompted a [second run](trials/reverse.csv) with the build order reversed. On CPython Balanced, compression split six wins apiece across twelve pairs. Extraction was faster with the new decoder in all twelve. On [enwik8](trials/validation.csv), a separate 100 MB Wikipedia sample, extraction took 20.0% less time at Balanced and 17.4% less at Maximum relative to the original packaged executable.

## Step 2. Profile-guided optimization

**Rejected for this profile.** We built the original source with Rust's profile generation and use flags. Training used a TAR of upstream `c1937db`, a copy of the control program and 60,000 generated JSON log lines. The training run packed and restored these at all three levels. Profiles were merged with the matching LLVM 22.1.2 tools. LLVM reported that the profile for a sample-prediction function was partially ignored.

[Held-out timings](trials/pgo.csv) showed no consistent improvement. In particular, Balanced compression took 7.6% longer on the mixed sample and 4.3% longer on full Silesia. Full Silesia Balanced extraction took 5.7% longer. The retained build uses no profile.

## Step 3. Combine the two byte comparisons

The general 32-byte sign mask used to reduce each 16-byte half separately, then join the results. The first pairwise addition now takes one input from each half and produces a single vector. Two more additions finish both reductions in parallel. This preserves the x86 bit order. The new test exercises 65,536 different combinations of sign bits in each half as well as nonzero lower bits.

We compared this change against the decoder-only build in [six compression and eight extraction pairs per row](trials/fused.csv). It cut median packing time for the CPython sample by 3.7% at Fast, 9.8% at Balanced and 8.4% at Maximum. Full Silesia took 5.5%, 5.5% and 8.9% less packing time, respectively. On the [separate enwik8 check](trials/mask-check.csv) the packing benefit was much smaller at 3.6%, 2.0% and 0.8%. Full Silesia Maximum extraction initially measured 4.6% slower than the decoder-only build, so we repeated that case separately with the builds reversed.

**Kept.** In the [20-pair repeat](trials/mask-reverse.csv) extraction wins split 10–10. Median elapsed time was 0.4255 s with the combined reductions and 0.4285 s with only the decoder change. The apparent extraction regression did not persist.

## Both changes against the original Mac executable

These tests compare the original packaged Mac build from `274a9ec` with both changes at `7078c98`. We ran [six compression pairs and ten cross-extraction pairs](trials/combined.csv) on each input and preset. The [enwik8 validation](trials/combined-holdout.csv) used the same design with separate data. The differences here were measured together, so there is no need to add the results of the separate experiments.

| Input | Preset | MB | Pack, s | Pack time saved | Extract, s | Extract time saved | Faster extractions |
|---|---|---:|---:|---:|---:|---:|---:|
| CPython source | Fast | 9.791 | 0.0459 → 0.0486 | -5.9% | 0.0277 → 0.0266 | +4.2% | 6/10 |
| CPython source | Balanced | 7.798 | 1.2271 → 1.1074 | +9.8% | 0.0843 → 0.0752 | +10.8% | 9/10 |
| CPython source | Maximum | 7.554 | 1.4335 → 1.3106 | +8.6% | 0.1320 → 0.1177 | +10.8% | 10/10 |
| CPython XZ | Fast | 22.621 | 0.0211 → 0.0200 | +5.2% | 0.0155 → 0.0157 | -1.1% | 5/10 |
| CPython XZ | Balanced | 22.405 | 0.0762 → 0.0685 | +10.2% | 0.0315 → 0.0285 | +9.4% | 10/10 |
| CPython XZ | Maximum | 22.375 | 0.1104 → 0.0996 | +9.8% | 0.0315 → 0.0274 | +13.3% | 9/10 |
| Mixed sample | Fast | 2.213 | 0.0371 → 0.0364 | +1.9% | 0.0142 → 0.0142 | 0.0% | 3/10 |
| Mixed sample | Balanced | 1.791 | 0.0834 → 0.0793 | +5.0% | 0.0504 → 0.0395 | +21.6% | 10/10 |
| Mixed sample | Maximum | 1.751 | 0.1840 → 0.1615 | +12.2% | 0.0517 → 0.0404 | +21.9% | 10/10 |
| Full Silesia | Fast | 57.706 | 0.2869 → 0.2748 | +4.2% | 0.1622 → 0.1513 | +6.7% | 9/10 |
| Full Silesia | Balanced | 48.065 | 0.4597 → 0.4449 | +3.2% | 0.4376 → 0.3485 | +20.4% | 10/10 |
| Full Silesia | Maximum | 42.593 | 1.8196 → 1.6504 | +9.3% | 0.4833 → 0.4244 | +12.2% | 10/10 |
| enwik8 | Fast | 31.651 | 0.1269 → 0.1237 | +2.5% | 0.0726 → 0.0726 | 0.0% | 4/10 |
| enwik8 | Balanced | 26.058 | 0.2423 → 0.2359 | +2.6% | 0.2261 → 0.1865 | +17.5% | 10/10 |
| enwik8 | Maximum | 23.176 | 0.5167 → 0.5108 | +1.1% | 0.2300 → 0.1954 | +15.0% | 10/10 |

## Fast repeat

Fast packed the CPython sample more slowly in the first six pairs. In a [longer repeat](trials/fast-reverse.csv) we ran 20 packing and 20 extraction pairs per input, reversing the build labels. The CSV calls the optimized program `control`. The table keeps the original build on the left. Furl Fast sometimes finishes in less than 20 ms, so small differences are sensitive to startup and scheduling.

| Input | Pack, s | Pack time saved | Faster packs | Extract, s | Extract time saved | Faster extractions |
|---|---:|---:|---:|---:|---:|---:|
| CPython source | 0.0473 → 0.0442 | +6.5% | 18/20 | 0.0270 → 0.0271 | -0.3% | 12/20 |
| CPython XZ | 0.0203 → 0.0201 | +0.7% | 11/20 | 0.0155 → 0.0156 | -1.1% | 10/20 |
| Mixed sample | 0.0378 → 0.0353 | +6.6% | 19/20 | 0.0146 → 0.0142 | +2.7% | 12/20 |
| Full Silesia | 0.3398 → 0.3290 | +3.2% | 12/20 | 0.1805 → 0.1708 | +5.4% | 15/20 |

The optimized program won 18 of 20 packing pairs on CPython source and 19 of 20 on the mixed sample. The XZ results were close to even. Treat these numbers as measurements of this Mac and these inputs. Timing a new workload is preferable to extrapolating from these medians.

## Reproduction

See the [build and comparison guide](README.md#compare-two-native-builds). The original executable came from the release build of `274a9ec`. The clean control and the candidates were built using `cargo build --locked --release --target aarch64-apple-darwin -p furl-cli` and macOS deployment target 14.4. The combined build includes both local optimization commits. To repeat the main trial, use `--packs 6 --rounds 10`. Add `--holdout` for enwik8. For the repeat of Fast, swap the executable arguments and pass `--levels 1 --packs 20 --rounds 20`. The two reverse-order CSVs for individual optimizations also put the newer executable first.

## Final verification

The selected source passed formatting, Clippy with warnings treated as errors, and 179 tests comprising 110 engine tests, 41 codec tests, 17 CLI tests and 11 archive tests. The upstream fixture generator was intentionally ignored. This included all 24 released archive fixtures and checks at 1, 2, 5, 32 and 100 threads. The optimized Mac and official Linux 1.5.5 executables read each other's archives and generated identical compressed payloads on the interoperability fixture at all three levels.

The optimized executable tested here has SHA-256 `249b8fb463a1e16ed87f155a3e1d847ff2edaaac8b66f1229eddc41c7fbdfa9a`. The original packaged executable has SHA-256 `c9d277855a692621dcbb09e2ff3756d2234e3cc80f5b7bb18a3e0ff64395c488`.

## Deduplication cache

For the [controlled measurements](trials/cache.csv), the reader before the cache change (`10b41d5`) and two cache variants used a fixed 1 GiB allowance. Each ran once, sequentially, with identical instrumentation and without flushing the system file cache. The existing Balanced archive was on an external SSD. The input is private, so only aggregate measurements are available. These timings measure whole-process verification. Throughput divides the uncompressed byte count by wall time.

| Variant | Wall time | Logical throughput | Peak resident memory | Repeat decodes |
|---|---:|---:|---:|---:|
| Original reader | 757.93 s | 268.4 MB/s | 2.995 GB | 5,812 |
| Batched reuse | 180.90 s | 1,124.7 MB/s | 3.949 GB | 589 |
| Batched reuse with expired buffers released | 197.06 s | 1,032.5 MB/s | 3.221 GB | 589 |

The first change groups nearby requests for overlapping ranges. If all the data fits, the reader still decodes each source only once. The second change returns expired buffers to the operating system under pressure. We kept both changes in `cf05081`. Releasing buffers cost 16.2 seconds compared with batching alone and saved 728 MB of peak resident memory. The cache allowance covers retained decoded bytes. Working buffers, index structures and allocator overhead also contribute to peak RAM.

The repeat-decode counters cover calls to reconstruct earlier ranges. Reread bytes count logical requests for compressed blocks, some of which macOS may serve from memory. The ordinary release executable used automatic sizing and no diagnostic counters. It completed verification in 200.51 seconds with 3.298 GB peak resident memory. Eleven separately restored files totaling 171.6 MB matched the originals byte for byte.

A small archive may have no cross-group references. In 24 alternating pairs on one such Fast Silesia archive, the new reader's median verification time was 0.0894 s versus 0.0906 s before. Median extraction time was 0.1370 s versus 0.1339 s before. The large-archive speedup does not generalize to every workload.

To try the release reader on an existing archive, run `./target/release/furl t "/path/to/archive.furl"`. The [Mac guide](README.md#checking-large-archives-with-repeated-data) describes the automatic memory limits.

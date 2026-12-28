# The engine

`src/api.rs` is its interface, for the app and the command line tool. The modules behind it are public for the tests, and for the mark of the web, which the app needs as
well. Nothing unwinds across the interface. Whatever can fail behind it returns a `Res<T>` = `Result<T, Fault>`.

| Folder | What | Guide |
|---|---|---|
| `src/base` | what all stands on: threads, memory, failing disks, what the systems do differently | below |
| `src/codec` | the methods; they know nothing about archives | [codec/CLAUDE.md](src/codec/CLAUDE.md) |
| `src/archive` | the files: packing, unpacking, the format, archives of other kinds | [archive/CLAUDE.md](src/archive/CLAUDE.md) |
| `src/image` | images of drives | below |
| `src/card` | the graphics card helps to undo block sorts | below |

## Rules for all of it

**The same archive on every PC**
- The archive must be the same whatever the number of threads (`any_number_of_threads` in `tests/archives.rs`). No decision may depend on timing, thread count, or
  bytes in the slack.
- Floating point in codecs: only IEEE operations with one possible result, no `mul_add`.
- Files are ordered by the UTF-16 units of their names (`sort_key`), which is not how Rust compares strings.

**Hostile input**
- Every number that comes from an archive is hostile, even with a valid checksum. New fields need checks in `Index::parse` or in the decoder, and a mutation in the
  fuzzer (`crates/furl-tests/src/bin/fuzz/vandal.rs`, `attacks.rs`).
- Check a number where it is read, not in the innermost loops: there it costs time and changes nothing.

**Memory that is refused, jobs that are cancelled**
- The code unwinds then (`NoMemory`, `Stopped`), as after a mistake, and `pool::attempt` makes a `Fault` of that. Tasks of the pool and the public functions go through
  it. A new thread, or a function that a library calls, has to do so itself. `panic = "unwind"` stays in the profiles.
- Lists that grow with the number of files or the size of a block use `base/heap.rs` (`add`, `gather`, `filled`, ...) instead of `push`, `collect` and `vec!`. Those end
  the program when there is no memory, and what it was making stays behind half done. For little things there is a reserve: when that is used, `heap::short()`
  ends the job. The fuzzer reports every request of 128 KB or more that nobody is prepared to see refused.
- Cancelling has to work within a fifth of a second. Tasks ask `Job::check()`, loops in codecs that take longer call `cancel_point()`, and what goes to somebody else's
  library goes there in small steps.
- A pause works in the same places: `StopToken::stopped()` does not come back before it is over. So whoever asks it must not hold a lock that the window or the thread that reports needs, and
  whoever must not wait asks `cancelled()`. What measures the time of a job uses `Status::seconds()`, which leaves pauses out.

**Buffers**
- They are readable `SLACK` bytes past their end, never more. Code that reads there does so on purpose.
- What is restored in its final place is never written past its end, because neighbouring pieces are restored by other threads at the same time. Decoders that may
  do that (`exe`, `lzp`) get memory of their own.
- While a task is in an `Arena` (`enter`), all memory comes from there and has to be back before the next one. What outlives the task, such as a finished payload,
  is made under `memory::outside()`.

**Disks that fail**
- A disk that fails under a mapped file raises an exception that Rust knows nothing of. `base/disk.rs` catches it within `attempt`, and leaves the code in between without
  dropping anything: nothing that others wait for (a lock, a `OnceLock` being filled) may be around it.

**Speed**
- First-touch page faults and memory bandwidth cost as much as the algorithms. Take working memory from a `Stock`, an `Arena` or a `PerThread`, and big buffers from
  `Buffer` (recycled by `base/memory.rs`), and give them back as soon as possible.
- Nothing big in a plain `thread_local!`: the system destroys those of all threads one after the other.
- Whatever changes the address space (mapping and unmapping files, big allocations, vectors that grow by megabytes) stops all other threads that need a fresh page. Do it
  once and early, never per block. The trace shows it as stages that are "running" much less than 90 % of their time.

**Apple Silicon fork**

- The ARM64 build uses `src/neon.rs` through the same `crate::simd` imports as x86-64. Keep packing, byte shuffles and rounding identical to x86. Run the frozen codec tests and the two-way archive comparison in [the Mac guide](../../apple-silicon/README.md).
- `base/system/macos.rs` provides Darwin memory, scheduling, and thread waits. macOS shares the POSIX backend in `archive/io/linux`, with `darwin.rs` for platform differences. Mapping is disabled unless a Darwin-specific recovery path for disk errors is implemented.

**Systems**
- What Windows and Linux do differently stands in `base/system` (memory, threads, processors, failing disks, ciphers, libraries, old character sets) and `archive/io`
  (files, mappings, names), each with a folder `windows` and a folder `linux` that have the same functions. For the tool that is `console`, for the tests
  `furl-tests/src/system` and `bin/fuzz/system`. All the rest does not ask where it runs. If it has to do something differently there is a constant for the
  reason: `CASE_MATTERS`, `HAS_LINKS`, `HAS_MODES`.
- The same files make the same archive on both, up to what only Linux has: rights that are not the usual ones, links, and names that Windows does not take
  (`archive/attributes.rs`, `io/linux/names.rs`).
- The program for Linux runs with glibc 2.17. What came later does not link in `build-linux.sh`, although `cargo build` on a new system takes it: go through
  `libc::syscall` or `dlsym` then. `tools/linux/glibc-2.17.txt` lists what is there.

## Images of drives (`src/image`)

Experimental: no more work goes into it before somebody uses it.

An image is one large file in an archive that keeps versions: a virtual disk (VHDX), which nobody ever writes to a disk before it is extracted. `Image` makes it up while
the `Writer` reads it (`io::MadeUp`, `Found::made`), so versions share what they have in common like those of any large file. `table.rs` finds the partitions
of a disk, or makes a table around a single volume; `ntfs.rs` says which clusters are in use, and takes out `pagefile.sys` and the like; `vhdx.rs` has what stands in
front of the blocks, and reads virtual disks of others. `volume.rs` and `shadow.rs` are for drives that are in use, on Windows alone: that takes administrator rights.

- A file that is made up (`MadeUp`) has to be the same whenever and in whatever order somebody reads it: the `Writer` reads some parts several times. What is random in
  it is made once, in `Image::of`.
- No test and no fuzzer opens a real drive or partition. Volumes for tests are files; `crates/furl-tests/tests/images/make.py` makes them on Linux, and says itself which
  clusters are in use. `tools/image-test.ps1` tries the rest with a virtual disk of its own.

## The graphics card (`src/card`)

It helps to undo block sorts if an archive has 700 MB of symbols or more in blocks of at least 4 MB (`LIMITS`). A thread of its own opens it while the job goes on
(`Help`), and it gets blocks as soon as it is there: `Decoder::send_to_card`, `wait_for_card`. Every block that comes back is checked, and after the first mistake
the processor does it all. `Helper` is what the unpacker knows of it; `vulkan.rs` is the real one, and `Pretended`, in the tests and the fuzzer, makes all kinds of
mistakes.

- Programs have to ask for all this with `allow_card()`: `Furl.sfx` does not, and so has none of it inside.
- What runs on the card is `unsort.comp`. After a change to it, compile it with the SDK of Vulkan, and commit both:
  `glslc --target-env=vulkan1.3 -O unsort.comp -o unsort.spv`.

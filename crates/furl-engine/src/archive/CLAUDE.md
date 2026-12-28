# Archives

How a folder becomes an archive and comes out again. The rules of [the engine](../../CLAUDE.md) go for all of it; `docs/FORMAT.md` has every byte of the format.

| Word | Meaning |
|---|---|
| group | up to 256 MB of the stream of contents, packed on its own |
| piece, block | what is left of a group is cut into pieces; a block has one or more of them, and a payload that one task makes and undoes |
| live bytes | long repeats are taken out of a group first. Everything behind that (extents, pieces, blocks) counts in the bytes that are left; `LiveMap` (`index.rs`) translates to raw positions |
| far copy | a copy from an earlier group |
| hole | a stretch of a group's memory that is no file's own, or that is made again in the end. Nobody may copy from there |
| lane | one kind of data (text, tables, programs, samples, photos, stored) on its way through the thorough way |
| vintage | which state of the codecs a group was made with |

## Packing (`create.rs`, `writer.rs`)

Scan folders, order files by type and name, cut the stream of contents into groups of 256 MB (192 for the thorough way, if there are several). A first look at every 64 KB
(`Survey` in `classify.rs`) and sampling for repeats (`repeats.rs`) come first; `-1` and `-2` only look at samples of a group that lies in one big file.
`encode_group` takes long repeats out and goes on in one of two ways:

- **Direct** (`direct.rs`, `-1` and `-2`): the samples decide how everything is cut and coded. Then each block is a single task, from the file or the group's memory to the
  finished payload, the longest first, in memory that the task before has used (`memory::Arena`). If a group lies in one big file, nothing reads it as a whole:
  every task reads its own piece and makes the checksum of that part of the file along with it.
- **Thorough** (`thorough.rs`, `-3`): lanes run side by side; each is a chain of `Pool::each` loops driven by a thread that only waits.

`-2` goes the thorough way, too, with smaller settings (`STANDARD`), where that hardly shows in the time. Tests change these limits to see all ways at work (`group::PATIENCE`):
- everything, if files have 48 KB or less on average, because to open them takes longer than all else;
- in haste (`MUCH`) what takes several groups, if files have 2 MB or less on average, but for groups that are full of packed data;
- else the text, if there is no more than 64 MB of it (`encode_little_text`).

`-1` gives its blocks to the quick codec, but if files have 48 KB or less on average to LZ with the quick search and the better coder (`SMALL_FILES` in `direct.rs`).

**Random values that come again far away**, as in lists of keys, show in no sample. The survey marks some places in all that is not text, and `Recurring` counts how many of the
marks stand elsewhere as well; such pieces (`Fate::Scattered`) go through LZ as one stream, also in the direct way (`encode_scattered`).

`pieces.rs` has what both ways need: cutting, trying samples in several ways (`decide`), payloads, and `Sequence`, which gives finished blocks their final order and lets the
writer have them while others are still being compressed. Groups overlap (`Flight`): the next one starts when the current one has hardly more left to begin than there are
threads (`RawGroup::nearly_done`).

## Copies from earlier groups (`earlier.rs`)

If an archive has several groups, each is also searched for what earlier ones have. Those are not in memory any more: `Knife` cuts all contents into pieces of about 1 KB, at
places that depend on the content alone, and `Earlier` keeps a fingerprint of 128 bits for each and where it came first. Pieces that come again are copied from there; what
repeats within the group itself is found in the same way, instead of by sampling. For the thorough way `Reading::fill_up` adds files to a group until 192 MB are left
besides the copies. Groups are loaded one after the other, while the one before is being packed, by threads that do nothing else (`Reading::readers`), so that the pool never
waits for the disk.

`read.rs` records which byte ranges each later group needs from each source (`Lending`). If all ranges fit through their last use, each source is decoded once.
Under pressure, a batch keeps nearby requests together. A range shared by several consumers occupies space only once. The bytes held times the distance in groups
cannot exceed the cache capacity for one batch. The total charge for active batches cannot exceed the cache budget. A miss always restores the current
request, even at zero budget. A hit must cover the entire request from that source. Only its last consumer releases the batch, after workers finish copying.
Tests vary the budget (`KEEP_AT_MOST`) and make groups small (`GROUP_SIZES`, `SmallGroups`) so even short inputs exercise cross-group copies and partial reads.

## Files that are packed already (`opened.rs`, `codec/replay`)

`-2` and `-3` open streams of DEFLATE that lie in files (ZIP members, GZIP, PNG, programs with such data). Their contents and *notes* come into the group behind all its files,
where they are found as copies or packed like anything else; the packed bytes become holes and are made again in the end (`Decoder::make_again`). `opened::find`
follows the streams and decides, `Found::open` takes the notes.

`-2` only opens what is worth its time (`the_best_of`, `Thrift`; the limits are in `group::PATIENCE`): streams with the least content for a packed byte come first, their sizes
come from headers, and contents go right behind the files. A group has two sizes then: `raw_size` is what belongs to files, `whole()` all it has in memory; `start`
counts the first, `held` the second, and far copies count in `held`.

## Photographs and sound

`-3` looks for JPEG pictures (`photos.rs`), also inside of other files, and undoes their Huffman code.

What the head of a WAV or AIFF file says about its samples is taken as it is (`sounds::find`; `-3` looks everywhere, `-2` at the beginning of files and of what TAR files have
inside), and `-2` does not even try anything else for them. Pieces end where big files do, also those inside of TAR files (`tar.rs`, `Border`), and at `-2` no sample of
one large file decides about another.

## Unpacking (`read.rs`, `decode.rs`)

Blocks are read when their turn comes. If a group lies inside one big file the results go straight into a mapping of it; one thread touches its pages ahead of the others, and
finished parts are let go of while others are still in work (`Needed`). Otherwise data goes to its file as soon as it is there. The order of work is up to an `Agenda`
(`base/agenda.rs`): the longest tasks first, but whatever a finished one leads to before the next long one, and block sorts as soon as an L3 cache has room for their
tables; threads with nothing else to do join them. There are no phases with a wait at their end.

## Versions (`ledger.rs`, `versions.rs`, `older.rs`, `forget.rs`)

An archive that keeps versions grows in place.
- `ledger.rs` has the two pages that take turns, the sheets, and `Book`, all that is known of versions.
- `versions.rs` makes another one, for `snapshot()` as well as for `update()`: `sort_out` finds what has not changed by size and date, the rest goes through the `Writer`, always
  by way of `fill_up`.
- `older.rs`: `Older` says what earlier versions have of these files: whole files under any name (`find_whole` unpacks the old one and compares), large pieces by
  fingerprints, and what lies in between by comparing it with the older self of the file byte by byte (`OldFile`). What is packed in files is looked up by its
  large pieces (`see_contents`).
- `forget.rs` takes versions out: `what_is_needed` goes through the groups from the last one on, `renew` packs one once more in place, `close_gaps` moves payloads.

Whatever such an archive is changed by, `turn_page` is the only thing that makes it count, and before that it reads back what is `Fresh`: new sheets, and the files of a new
version if they have 2 GB or less. `renew` compares checksums before and after, because the only other copy is about to go. Whoever opens an archive says how versions
are read (`container::Versions`): `open_own` does without, so `Furl.sfx` does not have any of that inside.

## Self-extracting archives (`program.rs`)

They are a program with an archive behind it; `Container::start` says where that begins, and all positions in the index count from there. The program is `Furl.sfx`, see
[the guide of the app](../../../furl-app/CLAUDE.md).

## Other kinds of archives (`other`)

`Contents` (`contents.rs`) is what all opened archives have in common: choosing files, safe names, writing to disk. `read.rs` has Furl's own kind, `open.rs` the others:
- `zip_archive.rs` reads ZIP itself;
- `system.rs` goes through the libarchive of Windows or Linux (`library.rs`, loaded when needed; GZIP is unpacked by `codec/deflate.rs`);
- `borrowed.rs` goes through 7z.dll (`seven_zip.rs`), which comes first for 7z and RAR: the one beside the program, as that is the one it was tested with, or else that
  of an installed 7-Zip.

`write.rs` creates and changes them. `ParallelPacker` (`pack.rs`) lets the library's single-threaded coders work on parts side by side and joins the results.

What old ZIP files are written in, and passwords for them, is ANSI and OEM (`old_code_pages()`), for the libraries of 7-Zip and Windows as well. So the programs' manifest
(`crates/furl.manifest`) must not switch the character set of the process to UTF-8. Tests have no manifest: what depends on one belongs in
`crates/furl-cli/tests/cli.rs`, which runs the real program.

## Rules that are easy to break

**Old archives**
- Every archive that a released version of Furl has made must open for ever; `released_archives` in `tests/archives.rs` tries some of each. Older versions of Furl need not
  open new ones, so archives always have the latest version of the format.
- Version 4 is out with Furl 1.5.0 and stays as it is. What comes next is version 5: whatever asks for `LATEST_VERSION` today because 1.5.0 has it has to ask for 4 from
  then on.

- `cut_overlaps()` opens archives of 1.5.0 in which copies overlap a little. That is only for whoever opens an archive.
- Before an archive takes its place, `can_be_opened()` reads what stands in the file with the strict rules, and archives that keep versions do so in `turn_page`. Never make that lenient, or mistakes of
  the packer show nowhere.

**Copies**
- A copy of something else spoils a file, and nothing but its checksum tells, when it is unpacked. Whoever turns anything into copies that `RepeatFinder::find` has not taken
  itself compares it first (`RawBytes::check`).
- Copies of a group are in order and never overlap, not even by a byte: `Index::parse` refuses the whole archive otherwise. Whoever fills what others leave counts every byte that is taken, however
  little it is. Furl 1.5.0 did not (`photos::leave_to_copies`), and nobody could open some of its archives (`nothing_is_copied_twice`).
- What a far copy takes must be its group's own: neither a far copy itself nor a hole, and no copy within a group may begin in a far one. So nobody has to follow chains.
  `Index::parse` refuses everything else, and the packer must never make it: always the first place that has a piece.
- What lies between the files of a group and belongs to none is a hole, whatever is in memory there while the group is packed: files that an earlier version has, or parts that
  were only restored as the source of a copy. `encode_group` closes these gaps before anybody looks for repeats (`nothing_is_copied_from_holes`).
- Nobody copies from bytes that are made again, not even other groups (`Batch::sort_out`, `Index::parse`), as they come into being last. Nor from the notes about packers, which lie behind `notes_begin()`: they
  have to be able to move when a group is packed again.
- Whoever cuts copies around something leaves crumbs, as little as a single byte. Whatever makes copies shorter counts with that (`keep_in_step`): Furl 1.5.0 to 1.5.2 made some of size -1.
- No lane sees a photo, and photos see nothing outside of them. Whatever one of them has in common with other data has to be a copy (`photos::leave_to_copies`), or it is
  stored twice.
- What goes to a lane of its own from the middle of other data leaves a gap of a multiple of 16 bytes (`Part::more`), so that the numbers behind it stay in step with those
  before.

**Fingerprints**
- They stand for contents that nobody can compare any more. Pieces are only remembered if their bytes really go into the archive. Whatever has been read for them and cannot
  be read again later ends the job (`Works::lost`), because other groups may rely on it.
- Those that are kept for later versions (`older.rs`) are of pieces that are their group's own from the first byte to the last. How `cut_by()` cuts must not change: old
  ones would find nothing any more.

**What somebody has already**
- A file that is going to be replaced stays until the new one is complete and checked: `Place::Beside` in `contents.rs` writes beside it and changes places in one step. Never delete first: a damaged archive,
  a full disk or somebody who cancels must not cost a good file. Kinds whose checksum is at the end say so (`tells_in_the_end`), and their files change places last.
- Extracting never replaces a file that the archive lies in (`is_own`), whatever somebody has answered. A kind that opens more files than the first one names them (`more_files`).
- What cannot be read stays in the next version as it was in the one before (`keep_unread`), even when an ordinary archive becomes version 1. The open index has that list.
  The base for storing differences may be much older. While a file may still need its previous copy, `Older` reserves that place in the stream for it alone. Links that lead to nothing count as unread:
  their drive may be missing. `Stats::stale` tells that something has been kept in this way, so that nobody forgets versions now. What has never been in the archive is no reason to wait, or a
  single file that is always locked would keep all versions for ever.
- A folder that could not be made gets no attributes or times. A file may stand in its place.
- What belongs to a folder is asked of `Family`, for extracting as for deleting: for Windows "Docs/a" and "docs/b" lie in the same one.

**Files**
- A file that has lost a part must never pass for complete. `Source::is_complete` compares what has been read of it with what should have been, at every part and in the end,
  and ends the job if there is no known reason. Whoever brings contents into a group in a new way has to count them there.
- A file is closed with its last byte, and if a group has been made right in a mapping of it (`Target::direct`), that memory is gone then. Whoever still reads from there
  afterwards has to count as a byte to come (`one_less` in `read.rs`). `test()` never shows that, as it maps nothing: extract to files as well.
- What Windows says about a link is about the link: 0 bytes, and a date of its own. `facts_of` and `list_folder` ask what is behind it. Which links to folders are followed is up to `Links` and `Entered`
  (`io/scan.rs`), for the app as well: some projects have more ways through their links than anybody can go. Whatever is left out has to be told, with its name in the archive (`Missed`).
- Files that are not mapped are written from front to back (`io::FrontToBack`): a write behind a gap makes NTFS fill it with zeros first.
- Map files only through `File`, `View` and `Mapping` in `io`. They ask which driver runs the disk and leave everything that is not NTFS, ReFS, exFAT or FAT by Microsoft
  unmapped. Never make sections of one file from several threads at once: StableBit DrivePool says it is NTFS, loses a lock then, and hangs the whole PC. The test
  `without_mappings` covers the other way.

**Memory of a group**
- Whoever reads it holds a copy of `RawGroup::owner` as long as it does, also in threads that count or look at samples: after an error or when everybody else is done, nothing
  else keeps it.

**Archives that keep versions**
- Nobody writes to a place that one of the two pages knows of, or whose page may still be the one that counts. First everything new, then `flush()`, then the page, then
  `flush()`: that is `turn_page()`. Before something is overwritten that the current state no longer needs, both pages have to know the new state (`Book::rewrite`).
- A group that is packed again (`renew`) keeps its place in the stream and must not get any longer, not by a byte, because the next one begins where it ends. Nothing of its own can be left of it: then it has copies only.
- To ask `decode_group` for no part of a group means all of it, with everything that takes from other groups.
- The end of the file is only cut by `Undo`, which looks at the pages itself, because the code may be unwinding, or behind what the current page knows of.
- `torn_writes`, `killed_at_any_moment` and `cargo fuzz --only attacks` (from "the power fails" on) try all of that.

**Linux**
- Nobody can keep others from changing a file there. So `File::open_still` always fails and inputs are read once, and whoever reads an archive that keeps versions has it
  `held()`, which is what `forget` looks for.
- What Linux takes from archives must stay in the folder that somebody has named: links are made when all else is done, nothing goes through one that is there already
  (`Ways` in `contents.rs`), and `disk_name` turns nothing back into a byte that is a letter, a dot or a `/`.

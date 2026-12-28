//! Furl's own archives: listing and decoding.
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use super::container::{Container, Versions};
use super::contents::{Contents, Kind, Listing, Request, Target, not_good};
use super::decode::{Ends, Ranges, Stretch, decode_group, needed_from_earlier, symbols_for_card};
use super::group::Job;
use super::index::{Group, Item, LANES, LiveMap, Repeat, group_at};
use super::io;
use super::progress::Status;
use crate::base::hash::{HASH_LEAF, hash_combine, hash_leaf};
use crate::base::heap::{self, Roomy, RoomyTable};
use crate::base::memory;
use crate::base::pool::{Pool, Priority, attempt, lock};
use crate::base::{Apart, Buffer, Fault, Handed, Res, Sent, trace};
use crate::card::Help;
use crate::*;

const LEAF: u64 = HASH_LEAF as u64;

pub struct Own {
    /// Without the items: these are in the list.
    c: Container,
    /// Nobody has asked for a certain version, so a test is about all of them.
    whole: bool,
}

/// `version`: if it keeps several, and not the latest one is wanted. `versions`: how to read such an archive; without that it is refused.
pub fn open(
    path: &Path, password: &str, version: Option<u32>, versions: Option<&'static Versions>, stop: &StopToken,
) -> Res<Contents<Own>> {
    let mut c = Container::of(io::File::open(path)?, password, version, versions, stop)?;
    let items = core::mem::take(&mut c.index.items);
    let mut info = ArchiveInfo {
        bytes_packed: c.file_size,
        format_version: c.header.version.into(),
        level: c.index.level,
        encrypted: c.header.encrypted,
        created: c.index.created,
        comment: c.index.comment.clone(),
        ..Default::default()
    };
    if let Some(book) = &c.book {
        info.versions = heap::gather(book.versions.iter().map(|v| v.about.clone()));
        let last = info.versions.last().map(|v| v.number);
        info.version = version.or(last).unwrap_or(0);
        info.can_change = info.version == last.unwrap_or(0);
        info.damaged = book.lost_the_newest;
    }
    if c.start != 0 {
        info.format = Format::SelfExtracting;
        info.format_name = "Furl, self-extracting".into();
    }
    let mut starts = HashSet::new();
    let mut is_new = |start: u64| {
        starts.make_room();
        starts.insert(start)
    };
    let twice = items.iter().filter(|f| f.size != 0 && !is_new(f.start)).map(|f| f.size).sum::<u64>();
    info.bytes_deduplicated = twice;
    let names: [&str; LANES] = ["Stored", "Text", "Tables", "Programs", "Pictures and sound"];
    let mut shares = names.map(|name| MethodShare { name: name.into(), bytes_in: 0, bytes_packed: 0 });
    for g in &c.index.groups {
        // what repeats in contents is no news to anybody
        let of_files = |x: &&Repeat| !x.is_hole() && x.to < g.raw_size;
        info.bytes_deduplicated += g.repeats.iter().filter(of_files).map(|x| x.size).sum::<u64>();
        info.bytes_opened += g.remakes.iter().map(|x| x.size).sum::<u64>();
        for b in &g.blocks {
            info.blocks += 1;
            let s = &mut shares[b.lane as usize];
            s.bytes_packed += u64::from(b.size);
            s.bytes_in += b.pieces.iter().map(|p| u64::from(p.size)).sum::<u64>();
        }
    }
    info.methods = shares.into_iter().filter(|s| s.bytes_in != 0).collect();
    let mut list = Listing::new(path.to_path_buf(), items, info);
    share_out(&mut list, &c.index.groups);
    Ok(Contents { list, kind: Own { c, whole: version.is_none() } })
}

/// The share of every file in the packed size: by the compression of the data it lies in.
fn share_out(list: &mut Listing, groups: &[Group]) {
    struct Span {
        begin: u64,
        end: u64,
        ratio: f64,
    }
    let mut spans: Vec<Span> = Vec::new();
    for g in groups {
        let live = LiveMap::new(&g.repeats, g.whole());
        // contents belong to those bytes of files that are made of them
        let mut opened = heap::filled(0.0, g.remakes.len());
        for b in &g.blocks {
            let raw: u64 = b.pieces.iter().map(|p| u64::from(p.size)).sum();
            let ratio = f64::from(b.size) / raw.max(1) as f64;
            for p in &b.pieces {
                live.each(p.offset, p.size.into(), |mut at, mut n| {
                    if at < g.raw_size {
                        let here = n.min(g.raw_size - at);
                        // what lies between slices is counted with them
                        let i = g.remakes.partition_point(|x| x.end() <= at);
                        if g.remakes.get(i).is_none_or(|x| x.to >= at + here) {
                            spans.add(Span { begin: g.start + at, end: g.start + at + here, ratio });
                        }
                        (at, n) = (at + here, n - here);
                    }
                    let mut i = g.remakes.partition_point(|x| x.from + x.content <= at);
                    while n != 0
                        && let Some(x) = g.remakes.get(i)
                    {
                        let here = n.min((x.from + x.content).saturating_sub(at));
                        opened[i] += ratio * here as f64;
                        (at, n, i) = (at + here, n - here, i + 1);
                    }
                });
            }
        }
        for (x, packed) in g.remakes.iter().zip(opened) {
            let begin = g.start + x.to;
            let size = x.end() - x.to;
            spans.add(Span { begin, end: begin + size, ratio: packed / size as f64 });
        }
    }
    spans.sort_unstable_by_key(|s| s.begin);
    let mut before = heap::list(spans.len() + 1);
    let mut sum = 0.0;
    before.push(sum);
    for s in &spans {
        sum += s.ratio * (s.end - s.begin) as f64;
        before.push(sum);
    }
    let packed_until = |at: u64| match spans.partition_point(|s| s.begin <= at) {
        0 => 0.0,
        i => before[i - 1] + spans[i - 1].ratio * (at.min(spans[i - 1].end) - spans[i - 1].begin) as f64,
    };
    for (e, &i) in list.entries.iter_mut().zip(&list.order) {
        let f = &list.items[i as usize];
        if f.size != 0 {
            e.packed = (packed_until(f.start + f.size) - packed_until(f.start) + 0.5) as u64;
        }
    }
}

/// The part of an item that lies in one group.
#[derive(Clone, Copy)]
struct Part {
    /// In the group.
    offset: u64,
    size: u64,
    item_offset: u64,
    item: u32,
    /// In the table of states.
    state: usize,
}

/// Who still needs the parts of a big file that is being made: one for every leaf that is still to come, and others who
/// look at them. A part that nobody needs can be let go of.
#[derive(Default)]
struct Needed(Vec<AtomicU32>);
impl Needed {
    /// Makes room for the parts up to a position in a file.
    fn grow(&mut self, until: u64, file_size: u64, part_size: u64) {
        while (self.0.len() as u64 * part_size) < until {
            let left = file_size - self.0.len() as u64 * part_size;
            self.0.add(AtomicU32::new(left.min(part_size).div_ceil(LEAF) as u32));
        }
    }
    /// Whether nobody keeps count, because the file has only one part.
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// False if the part has gone already.
    fn hold(&self, part: usize) -> bool {
        let more = |n: u32| if n != 0 { Some(n + 1) } else { None };
        self.0[part].fetch_update(Ordering::AcqRel, Ordering::Relaxed, more).is_ok()
    }
    /// True for the last one.
    fn drop(&self, part: usize) -> bool {
        self.0[part].fetch_sub(1, Ordering::AcqRel) == 1
    }
}

/// An item on its way.
#[derive(Default)]
struct State {
    left: AtomicU64,
    leaves: Vec<AtomicU64>,
    bad: AtomicBool,
    /// Of a file that has several.
    parts: Needed,
}

/// Touches the pages of a mapped file that is being made, before those come who have something to write. When many threads
/// need new pages of a file at the same time, they spend most of it waiting for each other in the system.
unsafe fn bring_in(at: *mut u8, size: u64, enough: &AtomicBool) {
    let _span = trace::span("bring in");
    for i in (0..size as usize).step_by(4096) {
        if enough.load(Ordering::Relaxed) {
            return;
        }
        // others may be writing there already
        let _ = AtomicU8::from_ptr(at.add(i)).compare_exchange(0, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}
const MANY_THREADS: usize = 8;

/// Memory for a group, made when somebody needs it.
#[derive(Default)]
struct Room {
    at: OnceLock<(Sent<*mut u8>, bool)>,
    making: Mutex<()>,
    memory: Handed<Buffer<u8>>,
}
impl Room {
    /// Where it is, and whether that is the file itself.
    fn get(&self, size: usize, direct: impl FnOnce() -> Res<Option<*mut u8>>) -> Res<(*mut u8, bool)> {
        if let Some((at, direct)) = self.at.get() {
            return Ok((at.get(), *direct));
        }
        let _making = lock(&self.making);
        if self.at.get().is_none() {
            let place = match direct()? {
                Some(at) => (Sent(at), true),
                None => {
                    // only one thread is here
                    let memory = unsafe { self.memory.get() };
                    memory.resize(size);
                    (Sent(memory.mut_ptr()), false)
                }
            };
            let _ = self.at.set(place);
        }
        let (at, direct) = self.at.get().unwrap();
        Ok((at.get(), *direct))
    }
}

/// Stretches of a group that later ones copy from, set aside until the last of them is done.
pub struct Kept {
    /// Their beginnings among all that groups have, and where they lie in `data`.
    pub places: Vec<(u64, usize)>,
    pub data: Buffer<u8>,
}
impl Kept {
    /// # Safety
    /// These stretches of the group have been restored at `raw`.
    unsafe fn new(g: &Group, which: &Ranges, raw: *const u8, pool: &Pool) -> Res<Self> {
        let _span = trace::span("keep");
        const TASK: usize = 1 << 20;
        let (mut places, mut tasks, mut size) = (Vec::new(), Vec::new(), 0);
        for s in which.iter() {
            places.add((g.held + s.offset, size));
            for skip in (0..s.size as usize).step_by(TASK) {
                tasks.add((s.offset as usize + skip, size + skip, TASK.min(s.size as usize - skip)));
            }
            size += s.size as usize;
        }
        let mut data = Buffer::<u8>::with_size(size);
        let all = Apart::new(&mut data);
        let raw = Sent(raw);
        pool.each(tasks.len(), Priority::Normal, |t| {
            let (from, to, n) = tasks[t];
            unsafe { all.part(to, n).copy_from_slice(core::slice::from_raw_parts(raw.get().add(from), n)) };
            Ok(())
        })?;
        Ok(Self { places, data })
    }
    pub fn copy(&self, at: u64, to: &mut [u8]) -> Res {
        let i = self.places.partition_point(|x| x.0 <= at).checked_sub(1).ok_or(Fault::Damaged)?;
        let (begin, place) = self.places[i];
        let from = place + (at - begin) as usize;
        to.copy_from_slice(self.data.get(from..from + to.len()).ok_or(Fault::Damaged)?);
        Ok(())
    }
}

/// Limit on decoded bytes retained between groups. A miss can start another batch.
fn room_to_keep() -> u64 {
    (memory::available() / 4).clamp(256 << 20, 4 << 30).min(KEEP_AT_MOST.load(Ordering::Relaxed))
}
/// Tests change it to see both ways at work.
pub static KEEP_AT_MOST: AtomicU64 = AtomicU64::new(u64::MAX);

/// Bytes from one source that must be available to a consumer.
#[derive(Default)]
struct Demand {
    at: usize,
    ranges: Ranges,
}

#[derive(Default)]
struct Plan {
    /// Consumers of this group, in reverse order after planning.
    pending: Vec<Demand>,
    /// Earlier groups that this group reads, once each.
    sources: Vec<usize>,
    /// Last consumer of the current batch, and its charge against the cache.
    until: usize,
    charged: u64,
}

/// What groups have to do with each other when some of them copy from others.
struct Lending<'a> {
    groups: &'a [Group],
    plans: Vec<Plan>,
    kept: Vec<Option<Kept>>,
    capacity: u64,
    room: u64,
    pressure: bool,
}
impl<'a> Lending<'a> {
    fn new(groups: &'a [Group]) -> Self {
        let any = groups.iter().any(|g| g.far_copies().next().is_some());
        let count = if any { groups.len() } else { 0 };
        let mut kept = heap::list(count);
        kept.resize_with(count, || None);
        let mut plans = heap::list(count);
        plans.resize_with(count, Plan::default);
        let capacity = if any { room_to_keep() } else { 0 };
        Self { groups, plans, kept, capacity, room: capacity, pressure: false }
    }
    fn any(&self) -> bool {
        !self.plans.is_empty()
    }

    /// The caller visits groups in order. Record only ranges needed for the
    /// requested files, including dependencies of opened streams.
    fn note(&mut self, k: usize, wanted: &[Stretch]) {
        let groups = self.groups;
        needed_from_earlier(&groups[k], wanted, |at, size| {
            let from = group_at(groups, at).unwrap();
            if self.plans[from].pending.last().is_none_or(|d| d.at != k) {
                self.plans[k].sources.add(from);
                self.plans[from].pending.add(Demand { at: k, ranges: Ranges::default() });
            }
            self.plans[from].pending.last_mut().unwrap().ranges.add(at - groups[from].held, size);
        });
    }

    /// If every source fits until its last use, keep the old single-decode
    /// policy even when consumers are very far apart. Count overlaps only once.
    fn prepare(&mut self, job: Job) -> Res {
        let mut release = heap::zeros::<u64>(self.plans.len());
        let mut free = self.capacity;
        for (k, plan) in self.plans.iter_mut().enumerate() {
            job.check()?;
            plan.pending.reverse();
            if !self.pressure
                && let Some(last) = plan.pending.first()
            {
                let mut all = Ranges::default();
                for d in &plan.pending {
                    job.check()?;
                    for s in d.ranges.iter() {
                        all.add(s.offset, s.size);
                    }
                }
                let bytes = all.iter().map(|s| s.size).sum::<u64>();
                if bytes > free {
                    self.pressure = true;
                } else {
                    free -= bytes;
                    release[last.at] += bytes;
                }
            }
            free += release[k];
        }
        Ok(())
    }

    /// Make a single batch for the current read and as many following reads
    /// as fit. Under pressure, charge for distance as well as size: half the
    /// cache can stay for two groups, a hundredth for a hundred groups.
    /// A miss for the current consumer is mandatory, even with zero cache.
    fn batch(&mut self, from: usize, k: usize, job: Job) -> Res<Option<Ranges>> {
        let plan = &mut self.plans[from];
        let mut ranges = Ranges::default();
        let mut bytes = 0u64;
        let mut until = k;
        if from != k && plan.pending.last().is_none_or(|d| d.at != k) {
            return Err(Fault::Damaged);
        }
        while let Some(d) = plan.pending.last() {
            job.check()?;
            let limit = match d.at.checked_sub(k).ok_or(Fault::Damaged)? {
                0 => u64::MAX,
                distance if self.pressure => self.room.min(self.capacity / distance as u64),
                _ => self.room,
            };
            // Both inputs are disjoint internally. Only the part not yet
            // covered needs space. Leave a non-fitting request for the next miss.
            let mut total = bytes;
            for s in d.ranges.iter() {
                let mut extra = s.size;
                ranges.each(s.offset, s.size, |_, n| extra -= n);
                total += extra;
                if total > limit {
                    break;
                }
            }
            if total > limit {
                break;
            }
            let d = plan.pending.pop().unwrap();
            until = d.at;
            bytes = total;
            if ranges.is_empty() {
                ranges = d.ranges;
            } else {
                for s in d.ranges.iter() {
                    ranges.add(s.offset, s.size);
                }
            }
        }
        plan.until = until;
        plan.charged = if until > k { bytes } else { 0 };
        self.room -= plan.charged;
        Ok((bytes != 0).then_some(ranges))
    }

    /// Restore missing sources before any worker starts copying. A hit means
    /// that every requested range from that source is already present.
    fn begin(&mut self, k: usize, c: &Container, job: Job, chained: bool) -> Res<Option<Ranges>> {
        if !self.any() {
            return Ok(None);
        }
        for i in 0..self.plans[k].sources.len() {
            let from = self.plans[k].sources[i];
            if self.kept[from].is_none() {
                let which = self.batch(from, k, job)?.ok_or(Fault::Damaged)?;
                self.kept[from] = Some(restore(c, &self.groups[from], &which, job, chained)?);
            }
        }
        self.batch(k, k, job)
    }

    /// Only sources actually used here can expire here. A one-use miss
    /// occupies scratch space for this group but has no cache charge.
    fn done(&mut self, k: usize, kept: Option<Kept>) {
        if !self.any() {
            return;
        }
        // A batch can occupy a recycled block much larger than its payload.
        // On expiry under pressure return those pages to the system.
        let _release = self.pressure.then(memory::goodbye);
        self.kept[k] = kept;
        for i in 0..self.plans[k].sources.len() {
            let from = self.plans[k].sources[i];
            let plan = &mut self.plans[from];
            if plan.until == k {
                self.kept[from] = None;
                self.room += core::mem::take(&mut plan.charged);
            }
        }
        debug_assert!(self.room <= self.capacity);
    }
    fn copy(&self, at: u64, to: &mut [u8]) -> Res {
        let from = group_at(self.groups, at).ok_or(Fault::Damaged)?;
        self.kept.get(from).and_then(Option::as_ref).ok_or(Fault::Damaged)?.copy(at, to)
    }
}

/// Restores parts of a group that others copy from, which never takes a third group.
pub fn restore(c: &Container, g: &Group, which: &Ranges, job: Job, chained: bool) -> Res<Kept> {
    let _span = trace::span("(restore again)");
    let wanted: Vec<Stretch> = heap::gather(which.iter());
    let mut memory = Buffer::<u8>::with_size(g.whole() as usize);
    let raw = Sent(memory.mut_ptr());
    let not_counted = AtomicU64::new(0);
    let ends = Ends {
        raw: &|| Ok(raw.get()),
        payload: &|b| c.read(g, b),
        ready: &|_, _| Ok(()),
        earlier: &|_, _| Err(Fault::Damaged),
    };
    // to ask for no part of a group means all of it, and that can take others
    if !wanted.is_empty() {
        decode_group(g, &wanted, ends, Job { bytes_done: &not_counted, ..job }, chained, None)?;
    }
    unsafe { Kept::new(g, which, raw.get(), job.pool) }
}

/// Reads files as if somebody extracted them, and says whether they are what they should be.
pub fn read_back(c: &Container, files: &[Item], pool: &Pool, stop: &StopToken) -> Res {
    struct Judge;
    impl Target for Judge {
        unsafe fn write(&self, _: u32, _: u64, _: &[u8]) -> Res {
            Ok(())
        }
        fn close(&self, _: u32, good: bool) -> Res {
            if good { Ok(()) } else { Err(Fault::Damaged) }
        }
    }
    let _span = trace::span("(read back)");
    let status = Status::new(Phase::Finishing, stop);
    let job = Job { pool, stop, bytes_done: &status.bytes_done };
    let items = heap::gather(0..files.len() as u32);
    decode_items(c, files, false, Request { items, target: &Judge, job, status: &status, limit: None })
}

impl Kind for Own {
    /// The index has been checked: there is as much content as it says.
    fn sizes_are_certain(&self) -> bool {
        true
    }
    fn decode(&self, list: &Listing, request: Request) -> Res {
        decode_items(&self.c, &list.items, list.info.level == Level::Maximum, request)
    }
    fn all_there_is(&self) -> Res<Option<Vec<Item>>> {
        let all = self.c.versions.filter(|_| self.whole && self.c.book.is_some()).map(|v| (v.all_files)(&self.c));
        all.transpose()
    }
}
/// Restores some files. `chained`: see `decode_group()`.
pub fn decode_items(c: &Container, items: &[Item], chained: bool, request: Request) -> Res {
    let _span = trace::span("(contents)");
    let Request { items: mut wanted, target, job, status, limit } = request;
    let item = |i: u32| &items[i as usize];
    wanted.retain(|&i| !item(i).folder && item(i).size != 0);
    wanted.sort_unstable_by_key(|&i| item(i).start);
    let check = limit.is_none();
    let size_of = |f: &Item| f.size.min(limit.unwrap_or(u64::MAX));
    let new = |i: &u32| State { left: AtomicU64::new(size_of(item(*i))), ..Default::default() };
    let mut states: Vec<State> = heap::gather(wanted.iter().map(new));
    let part_size = io::part_size();
    // which stretches of a group are wanted, and by whom; to be asked for one group after the other
    let parts_of = |g: &Group, first: &mut usize| {
        while wanted.get(*first).is_some_and(|&i| item(i).start + size_of(item(i)) <= g.start) {
            *first += 1;
        }
        let mut parts: Vec<Part> = Vec::new();
        for (state, &i) in wanted.iter().enumerate().skip(*first) {
            let f = item(i);
            if f.start >= g.end() {
                break;
            }
            let (a, b) = (f.start, f.start + size_of(f));
            if b > g.start {
                let (from, to) = (a.max(g.start), b.min(g.end()));
                parts.add(Part { offset: from - g.start, size: to - from, item_offset: from - a, item: i, state });
            }
        }
        parts
    };
    let groups = &c.index.groups;
    let bytes: u64 = wanted.iter().map(|&i| size_of(item(i))).sum();
    let help = Help::ask(symbols_for_card(groups).min(bytes));
    let mut lending = Lending::new(groups);
    if lending.any() {
        let mut first = 0;
        for (k, g) in groups.iter().enumerate() {
            job.check()?;
            let parts = parts_of(g, &mut first);
            if !parts.is_empty() {
                lending.note(k, &stretches(g, &parts));
            }
        }
        lending.prepare(job)?;
    }
    let mut first = 0;
    for (k, g) in groups.iter().enumerate() {
        job.check()?;
        let parts = parts_of(g, &mut first);
        let keep = lending.begin(k, c, job, chained)?;
        if parts.is_empty() && keep.is_none() {
            continue;
        }
        for p in &parts {
            // the next group goes on where a leaf begins
            if check && p.item_offset % LEAF != 0 {
                return Err(Fault::Damaged);
            }
            let (s, f, until) = (&mut states[p.state], item(p.item), p.item_offset + p.size);
            if check && f.size > part_size {
                s.parts.grow(until, f.size, part_size);
            }
            // room for as many checksums as there is content, not for as many as a file claims to need
            let more = until.div_ceil(LEAF).saturating_sub(s.leaves.len() as u64);
            s.leaves.add_each((0..more as usize).map(|_| AtomicU64::default()));
        }
        // it is work as well
        status.bytes_opened.fetch_add(g.opened, Ordering::Relaxed);
        let of_group = OfGroup {
            c,
            g,
            items,
            target,
            request: Common { job, status, check, part_size },
            states: &states,
            parts: &parts,
            keep: keep.as_ref(),
            lending: &lending,
            help: help.as_ref(),
        };
        let kept = of_group.decode(chained)?;
        lending.done(k, kept);
        for p in &parts {
            let s = &mut states[p.state];
            if *s.left.get_mut() == 0 {
                s.leaves = Vec::new();
            }
        }
    }
    job.pool.trim_memory();
    for (s, &i) in states.iter().zip(&wanted) {
        let path = Path::new(&item(i).path);
        if s.bad.load(Ordering::Relaxed) {
            return Err(not_good(path).into());
        }
        // nobody writes to holes, so a file that lies over one never gets complete
        if s.left.load(Ordering::Relaxed) != 0 {
            return Err(Error::new(Errc::Corrupt, "A part of the content is missing.", path).into());
        }
    }
    Ok(())
}

/// Everything if that is what the parts are together.
fn stretches(g: &Group, parts: &[Part]) -> Vec<Stretch> {
    let covered: u64 = parts.iter().map(|p| p.size).sum();
    let some = parts.iter().filter(|_| covered < g.raw_size);
    heap::gather(some.map(|p| Stretch { offset: p.offset, size: p.size }))
}

#[derive(Clone, Copy)]
struct Common<'a> {
    job: super::group::Job<'a>,
    status: &'a super::progress::Status,
    /// Whether checksums are made.
    check: bool,
    part_size: u64,
}
struct OfGroup<'a> {
    c: &'a Container,
    g: &'a Group,
    items: &'a [Item],
    target: &'a dyn Target,
    request: Common<'a>,
    states: &'a [State],
    /// Sorted by offset; they do not overlap. There may be none if later groups need something.
    parts: &'a [Part],
    /// What to set aside for them.
    keep: Option<&'a Ranges>,
    lending: &'a Lending<'a>,
    help: Option<&'a Help>,
}
/// How much is still to come of every part of the group, and of every leaf of those that have several.
struct Left {
    parts: Vec<AtomicU64>,
    /// Of every part, its place in `leaves`; and the end.
    first: Vec<usize>,
    leaves: Vec<AtomicU32>,
}
impl Left {
    fn new(parts: &[Part]) -> Self {
        let mut left = Self { parts: heap::list(parts.len()), first: heap::list(parts.len() + 1), leaves: Vec::new() };
        left.first.push(0);
        for p in parts {
            left.parts.push(AtomicU64::new(p.size));
            if p.size > LEAF {
                let sizes = (0..p.size).step_by(HASH_LEAF).map(|at| AtomicU32::new(LEAF.min(p.size - at) as u32));
                left.leaves.add_each(sizes);
            }
            left.first.push(left.leaves.len());
        }
        left
    }
    /// None for small ones.
    fn leaves_of(&self, part: usize) -> Option<&[AtomicU32]> {
        Some(&self.leaves[self.first[part]..self.first[part + 1]]).filter(|x| !x.is_empty())
    }
}

impl OfGroup<'_> {
    fn done_with(&self, p: &Part, part: usize) {
        let needed = &self.states[p.state].parts;
        if !needed.is_empty() && needed.drop(part) {
            self.target.let_go(p.item, part);
        }
    }

    fn decode(&self, chained: bool) -> Res<Option<Kept>> {
        let (g, parts, target) = (self.g, self.parts, self.target);
        let Common { job, status, check, part_size } = self.request;
        let mut wanted = stretches(g, parts);
        if let Some(keep) = self.keep
            && (parts.is_empty() || !wanted.is_empty())
        {
            wanted.add_each(keep.iter());
        }
        // Where the group goes: a group that is all one file is decoded straight into that file. To make room for a big file,
        // or to get rid of the one that is in its place, takes a moment, in which the decoding can already begin.
        let one_file = check && parts.len() == 1 && parts[0].size == g.raw_size && g.opened == 0;
        let room = Room::default();
        let place = || {
            let direct = || if one_file { target.direct(parts[0].item, parts[0].item_offset) } else { Ok(None) };
            room.get(g.whole() as usize, direct)
        };
        let left = Left::new(parts);
        let enough = AtomicBool::new(false);
        std::thread::scope(|scope| {
            /// Whatever happens, the thread below does not keep others waiting.
            struct Enough<'a>(&'a AtomicBool);
            impl Drop for Enough<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
            let _enough = Enough(&enough);
            let early = Mutex::new(None);
            if g.raw_size >= 1 << 20 {
                let begin = || {
                    // whoever needs it will try again if this fails, and report it
                    let _ = attempt(|| {
                        let (at, direct) = place()?;
                        if !direct || job.pool.size() < MANY_THREADS {
                            return Ok(());
                        }
                        let p = &parts[0];
                        let needed = &self.states[p.state].parts;
                        let (mut from, end) = (p.item_offset, p.item_offset + p.size);
                        while from < end {
                            let part = (from / part_size) as usize;
                            let to = end.min((part as u64 + 1) * part_size);
                            if needed.is_empty() || needed.hold(part) {
                                let at = unsafe { at.add((from - p.item_offset) as usize) };
                                let r = attempt(|| {
                                    unsafe { bring_in(at, to - from, &enough) };
                                    Ok(())
                                });
                                self.done_with(p, part);
                                r?;
                            }
                            from = to;
                        }
                        Ok(())
                    });
                };
                let thread = std::thread::Builder::new().name("furl bring in".into()).spawn_scoped(scope, begin);
                *lock(&early) = thread.ok();
            }

            // A file that is complete is closed, and if the group has been made right in it, that takes the memory away. So whoever
            // still wants to read from there afterwards counts as one more byte to come.
            let one_less = |p: &Part, n: u64| -> Res {
                let s = &self.states[p.state];
                if s.left.fetch_sub(n, Ordering::AcqRel) != n {
                    return Ok(());
                }
                let _span = trace::span("finish file");
                let f = &self.items[p.item as usize];
                let leaves: Vec<u64> = heap::gather(s.leaves.iter().map(|x| x.load(Ordering::Relaxed)));
                let good = !check || hash_combine(&leaves, f.size) == f.checksum;
                if one_file && let Some(early) = lock(&early).take() {
                    enough.store(true, Ordering::Relaxed);
                    let _ = early.join();
                }
                target.close(p.item, good)?;
                if !good {
                    s.bad.store(true, Ordering::Relaxed);
                }
                status.files_done.fetch_add(1, Ordering::Relaxed);
                Ok(())
            };
            let stays = one_file && self.keep.is_some();
            if stays {
                self.states[parts[0].state].left.fetch_add(1, Ordering::Relaxed);
            }

            // Every stretch goes out as soon as it is there, by the thread that has it in its cache. Checksums need whole
            // leaves; the thread that brings the last bytes of one computes it. Small files wait until they are complete and are
            // written at once.
            let arrived = |i: usize, at: u64, n: u64| -> Res {
                let (p, s) = (&parts[i], &self.states[parts[i].state]);
                let (raw, direct) = place()?;
                // the stretch is complete, and so is what the counters below say
                let data = |at: u64, n: u64| unsafe {
                    core::slice::from_raw_parts(raw.add((p.offset + at) as usize), n as usize)
                };
                let leaf_at = (p.item_offset / LEAF) as usize;
                let leaves = left.leaves_of(i);
                if let Some(leaves) = leaves {
                    if !direct {
                        // the memory stays until the group is done
                        unsafe { target.write(p.item, p.item_offset + at, data(at, n)) }?;
                    }
                    let mut x = at;
                    while check && x < at + n {
                        let k = x / LEAF;
                        let end = (at + n).min((k + 1) * LEAF);
                        let bytes = (end - x) as u32;
                        if leaves[k as usize].fetch_sub(bytes, Ordering::AcqRel) == bytes {
                            let h = hash_leaf(data(k * LEAF, LEAF.min(p.size - k * LEAF)), 0);
                            s.leaves[leaf_at + k as usize].store(h, Ordering::Relaxed);
                            self.done_with(p, ((p.item_offset + k * LEAF) / part_size) as usize);
                        }
                        x = end;
                    }
                }
                if left.parts[i].fetch_sub(n, Ordering::AcqRel) != n {
                    return Ok(());
                }
                if leaves.is_none() {
                    if check {
                        s.leaves[leaf_at].store(hash_leaf(data(0, p.size), 0), Ordering::Relaxed);
                    }
                    if !direct {
                        unsafe { target.write(p.item, p.item_offset, data(0, p.size)) }?;
                    }
                    if check {
                        self.done_with(p, (p.item_offset / part_size) as usize);
                    }
                }
                one_less(p, p.size)
            };
            let ready = |offset: u64, size: u64| {
                let first = parts.partition_point(|p| p.offset + p.size <= offset);
                for (i, p) in parts.iter().enumerate().skip(first).take_while(|(_, p)| p.offset < offset + size) {
                    job.check()?; // there can be thousands of small files in it
                    let (a, b) = (offset.max(p.offset), (offset + size).min(p.offset + p.size));
                    arrived(i, a - p.offset, b - a)?;
                }
                Ok(())
            };
            // Compressed blocks are read when they are needed, by the thread that needs them. A mapping of the archive would
            // bring more work with it than the copying, and most of that in the end, when nobody else has anything to do.
            let payload = |b: usize| {
                let _span = trace::span("read");
                status.bytes_packed.fetch_add(g.blocks[b].size.into(), Ordering::Relaxed);
                self.c.read(g, b)
            };
            // what repeats are copied from is needed until all of them have been made, and what is kept until it is
            let mut sources: Vec<usize> = Vec::new();
            if one_file && !self.states[parts[0].state].parts.is_empty() {
                let from = parts[0].item_offset;
                let mut is_source = vec![false; ((from + g.raw_size - 1) / part_size + 1) as usize];
                let mut needs = |offset: u64, size: u64| {
                    let (first, last) = ((from + offset) / part_size, (from + offset + size - 1) / part_size);
                    is_source[first as usize..=last as usize].fill(true);
                };
                for c in g.repeats.iter().filter(|c| !c.is_hole() && !c.is_far()) {
                    needs(c.from as u64, c.size);
                }
                self.keep.iter().flat_map(|x| x.iter()).for_each(|s| needs(s.offset, s.size));
                let needed = &self.states[parts[0].state].parts;
                sources.extend((0..is_source.len()).filter(|&part| is_source[part] && needed.hold(part)));
            }
            let raw = || place().map(|(at, _)| at);
            let earlier = |at: u64, to: &mut [u8]| self.lending.copy(at, to);
            let ends = Ends { raw: &raw, payload: &payload, ready: &ready, earlier: &earlier };
            decode_group(g, &wanted, ends, job, chained, self.help)?;
            let kept = match self.keep {
                Some(which) => Some(unsafe { Kept::new(g, which, raw()?, job.pool) }?),
                None => None,
            };
            for part in sources {
                self.done_with(&parts[0], part);
            }
            if stays {
                one_less(&parts[0], 1)?;
            }
            Ok(kept)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_job(test: impl FnOnce(Job)) {
        let pool = Pool::new(1).unwrap();
        let stop = StopToken::new();
        attempt(|| {
            test(Job { pool: &pool, stop: &stop, bytes_done: &AtomicU64::default() });
            Ok(())
        })
        .unwrap();
    }

    fn groups(n: usize) -> Vec<Group> {
        (0..n).map(|k| Group { held: 100 * k as u64, raw_size: 100, ..Default::default() }).collect()
    }

    fn copy(groups: &mut [Group], k: usize, source: u64, size: u64) {
        let g = &mut groups[k];
        let to = g.repeats.last().map_or(0, Repeat::end);
        g.repeats.push(Repeat { to, from: source as i64 - g.held as i64, size });
    }

    fn plan<'a>(groups: &'a [Group], cap: u64, job: Job) -> Lending<'a> {
        let mut l = Lending::new(groups);
        l.capacity = cap;
        l.room = cap;
        for i in 0..groups.len() {
            l.note(i, &[]);
        }
        l.prepare(job).unwrap();
        l
    }

    #[test]
    fn one_miss_covers_the_next_consumers_and_releases_the_bytes() {
        with_job(|job| {
            let mut g = groups(9);
            // The first use is far away, then two adjacent groups need overlapping ranges.
            copy(&mut g, 4, 10, 5);
            copy(&mut g, 5, 12, 4);
            copy(&mut g, 5, 13, 2);
            copy(&mut g, 6, 14, 3);
            copy(&mut g, 8, 70, 40);
            let mut l = plan(&g, 14, job);
            assert!(l.pressure);
            assert!(l.batch(0, 0, job).unwrap().is_none());
            assert_eq!(l.plans[5].sources, [0]);
            let first = l.batch(0, 4, job).unwrap().unwrap();
            let parts: Vec<_> = first.iter().map(|s| (s.offset, s.size)).collect();
            assert_eq!(parts, [(10, 7)]);
            assert_eq!(l.room, 7);
            assert_eq!(l.plans[0].until, 6);
            let data: Vec<u8> = (0..100).collect();
            l.kept[0] = Some(unsafe { Kept::new(&g[0], &first, data.as_ptr(), job.pool) }.unwrap());
            for k in 4..=6 {
                for r in g[k].far_copies() {
                    let mut out = vec![0; r.size as usize];
                    let at = g[k].source_of(r);
                    l.copy(at, &mut out).unwrap();
                    assert_eq!(out, data[at as usize..(at + r.size) as usize]);
                }
                l.done(k, None);
            }
            assert_eq!(l.room, 14);
            assert!(l.kept[0].is_none());
            let large = l.batch(0, 8, job).unwrap().unwrap();
            assert_eq!(large.iter().next().unwrap().size, 40);
            assert_eq!(l.room, 14);
            l.done(8, None);
            assert_eq!(l.room, 14);
        });
    }

    #[test]
    fn enough_room_keeps_distant_overlapping_requests_and_zero_room_still_reads() {
        with_job(|job| {
            let mut g = groups(12);
            copy(&mut g, 2, 0, 12);
            copy(&mut g, 11, 6, 10);
            let mut full = plan(&g, 16, job);
            assert!(!full.pressure);
            assert!(full.batch(0, 0, job).unwrap().is_some());
            assert_eq!((full.room, full.plans[0].until), (0, 11));
            let mut none = plan(&g, 0, job);
            assert!(none.batch(0, 0, job).unwrap().is_none());
            for k in [2, 11] {
                assert!(none.batch(0, k, job).unwrap().is_some());
                assert_eq!(none.plans[0].until, k);
                none.done(k, None);
                assert_eq!(none.room, 0);
            }
        });
    }

    #[test]
    fn interleaved_sources_cover_exactly_the_requested_bytes() {
        with_job(|job| {
            let mut g = groups(48);
            let mut seed = 19u32;
            let mut next = |n| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 8) as u64 % n
            };
            for k in 6..g.len() {
                for _ in 0..10 {
                    copy(&mut g, k, next(6) * 100 + next(90), next(9) + 1);
                }
            }
            let raw: Vec<u8> = (0..600).map(|i| (i * 43) as u8).collect();
            for cap in [0, 1, 16, 63, 117, 256, 512, 600] {
                let mut l = plan(&g, cap, job);
                let make = |from: usize, which: &Ranges| unsafe {
                    Kept::new(&g[from], which, raw.as_ptr().add(100 * from), job.pool).unwrap()
                };
                for (k, group) in g.iter().enumerate() {
                    for &from in &l.plans[k].sources.clone() {
                        if l.kept[from].is_none() {
                            let which = l.batch(from, k, job).unwrap().unwrap();
                            l.kept[from] = Some(make(from, &which));
                        }
                    }
                    for c in group.far_copies() {
                        let at = group.source_of(c);
                        let mut out = vec![0; c.size as usize];
                        l.copy(at, &mut out).unwrap();
                        assert_eq!(out, raw[at as usize..(at + c.size) as usize]);
                    }
                    let keep = l.batch(k, k, job).unwrap().map(|which| make(k, &which));
                    l.done(k, keep);
                    let live: u64 = l.kept.iter().flatten().map(|x| x.data.len() as u64).sum();
                    assert_eq!(l.room + live, cap);
                }
                assert!(l.kept.iter().all(Option::is_none));
                assert!(l.plans.iter().all(|p| p.pending.is_empty()));
            }
        });
    }

    #[test]
    fn planning_respects_partial_reads_and_cancellation() {
        with_job(|job| {
            let mut g = groups(3);
            copy(&mut g, 2, 8, 24);
            let mut l = Lending::new(&g);
            l.capacity = 8;
            l.room = 8;
            l.note(2, &[Stretch { offset: 4, size: 8 }]);
            l.prepare(job).unwrap();
            let which = l.batch(0, 0, job).unwrap().unwrap();
            let spans: Vec<_> = which.iter().map(|s| (s.offset, s.size)).collect();
            assert_eq!(spans, [(12, 8)]);
            job.stop.stop();
            assert!(matches!(Lending::new(&g).prepare(job), Err(Fault::Cancelled)));
        });
    }
}

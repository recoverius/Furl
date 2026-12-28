//! Apple Silicon, macOS 14.4 and newer. POSIX character conversions and
//! RustCrypto are shared with the Linux backend.
use crate::base::topology::CacheGroup;
use core::ffi::c_void;
use core::sync::atomic::AtomicU32;
#[path = "linux/crypto.rs"]
pub mod crypto;
#[allow(deprecated)] // libc 0.2 exposes Darwin iconv.
#[path = "linux/letters.rs"]
mod letters;
#[path = "linux/library.rs"]
mod library;
#[path = "mac_memory.rs"]
mod memory;
pub use letters::*;
pub use library::*;
pub use memory::*;

// Apple schedules threads across its performance and efficiency clusters.
// No usable CPU pinning API, so present one pool as on Linux without an L3.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Processors;
impl Processors {
    pub fn this_one() -> Self {
        Self
    }
    pub fn has(&self, _: &Self) -> bool {
        true
    }
}
pub fn processor_count() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}
pub fn find_caches() -> Vec<CacheGroup> {
    let mut l2: u64 = 0;
    let mut len = size_of_val(&l2);
    unsafe { libc::sysctlbyname(c"hw.l2cachesize".as_ptr(), (&raw mut l2).cast(), &mut len, core::ptr::null_mut(), 0) };
    vec![CacheGroup { processors: Processors, threads: processor_count(), bytes: l2.max(8 << 20) as usize }]
}
pub struct StayNear;
impl StayNear {
    pub fn to(_: &CacheGroup) -> Self {
        Self
    }
}
// The ARM64 build has no x86 processor check. NEON is mandatory on Apple Silicon.
pub unsafe extern "C" fn look_at_processor() -> i32 {
    0
}
#[macro_export]
macro_rules! before_everything {
    ($name:ident, $f:expr) => {
        #[used]
        #[unsafe(link_section = "__DATA,__mod_init_func")]
        static $name: unsafe extern "C" fn() -> i32 = $f;
    };
}

pub fn sleep_on(place: &AtomicU32, value: u32) {
    unsafe { libc::os_sync_wait_on_address(place.as_ptr().cast(), value.into(), 4, 0) };
}
pub fn wake_all(place: *const AtomicU32) {
    // The address is a key only. Its object may have gone away already.
    unsafe { libc::os_sync_wake_by_address_all(place.cast_mut().cast(), 4, 0) };
}
pub fn raise_priority() {}
pub fn thread_time() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
pub struct ThreadClock;
impl ThreadClock {
    pub fn new() -> Self {
        Self
    }
    pub fn per_millisecond(&self) -> f64 {
        1e6
    }
}

/// macOS uses only positional file I/O. Disk errors come from read/write
/// results, never from touching a mapped file.
///
/// # Safety
/// Caller supplies the argument and callback described by with_disk.
pub unsafe fn call_with_disk(f: unsafe extern "C-unwind" fn(*mut c_void), x: *mut c_void) -> bool {
    f(x);
    true
}

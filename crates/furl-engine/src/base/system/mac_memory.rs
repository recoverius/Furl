//! Virtual address reservations for the engine on Darwin.
use core::ffi::c_void;
use core::ptr::null_mut;
use libc::{MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_NONE, PROT_READ, PROT_WRITE, mmap, mprotect, munmap};
use std::sync::OnceLock;

fn map(bytes: usize, access: i32) -> *mut u8 {
    let p = unsafe { mmap(null_mut(), bytes, access, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) };
    if p == MAP_FAILED { null_mut() } else { p.cast() }
}
/// A block of so many bytes, a multiple of 64 KB, with zeros in it. Large ones can be given back in parts of `slice` bytes, which several
/// threads can share: then the second number is `slice`, else 0. Null if there is no memory.
pub fn big_block(bytes: usize, slice: usize) -> (*mut u8, usize) {
    let p = map(bytes, PROT_READ | PROT_WRITE);
    (p, if bytes >= 2 * slice { slice } else { 0 })
}
/// Address space alone. `commit()` puts memory there. Null if there is none.
pub fn reserve(bytes: usize) -> *mut u8 {
    map(bytes, PROT_NONE)
}
/// False if there is no memory.
///
/// # Safety
/// The stretch lies in what `reserve()` has given, and begins and ends with a page.
pub unsafe fn commit(at: *mut u8, bytes: usize) -> bool {
    mprotect(at.cast::<c_void>(), bytes, PROT_READ | PROT_WRITE) == 0
}
/// Takes the memory away again and leaves the address space reserved.
///
/// # Safety
/// `commit()` has put it there, and nobody uses it any more.
#[cfg(feature = "testing")]
pub unsafe fn withdraw(at: *mut u8, bytes: usize) {
    let way = MAP_PRIVATE | MAP_ANONYMOUS | libc::MAP_FIXED;
    mmap(at.cast::<c_void>(), bytes, PROT_NONE, way, -1, 0);
}
/// # Safety
/// It lies in a block or in what `reserve()` has given, and nobody uses it any more.
pub unsafe fn give_back(at: *mut u8, bytes: usize) {
    munmap(at.cast::<c_void>(), bytes);
}

/// Estimate immediately reclaimable memory without assuming a 4 KiB page.
#[allow(deprecated)] // libc 0.2 exposes mach_host_self.
pub fn available() -> u64 {
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    let mut vm: libc::vm_statistics64 = unsafe { core::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    unsafe {
        if libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count) != 0 {
            return 512 << 20;
        }
        (u64::from(vm.free_count) + u64::from(vm.inactive_count)) * libc::sysconf(libc::_SC_PAGESIZE) as u64
    }
}
pub fn left_to_ask_for() -> u64 {
    available()
}

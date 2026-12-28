//! Darwin-specific parts of the Unix file backend.
use super::*;
pub(super) use libc::{
    __error as __errno_location, fstat as fstat64, ftruncate as ftruncate64, lseek as lseek64, pread as pread64,
    pwrite as pwrite64, stat as stat64,
};

pub(super) unsafe fn fdatasync(fd: c_int) -> c_int {
    if fcntl(fd, F_FULLFSYNC) == 0 { 0 } else { fsync(fd) }
}

// Capture the mask before the CLI starts worker threads. Darwin has no /proc.
// While querying it, permissions can only become more restrictive.
static MASK: AtomicU32 = AtomicU32::new(0o077);
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static SAVE_MASK: extern "C" fn() = {
    extern "C" fn save() {
        unsafe {
            let old = umask(0o777);
            umask(old);
            MASK.store(old.into(), Ordering::Relaxed);
        }
    }
    save
};
pub(super) fn umask_here() -> u32 {
    MASK.load(Ordering::Relaxed)
}

// A snapshot of a symlink target is short and immutable. No memfd required.
struct Target(Vec<u8>);
impl MadeUp for Target {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn is_still(&self) -> bool {
        true
    }
    fn read_at(&self, offset: u64, to: &mut [u8]) -> Result<usize> {
        let bytes = self.0.get(offset as usize..).unwrap_or_default();
        let n = bytes.len().min(to.len());
        to[..n].copy_from_slice(&bytes[..n]);
        Ok(n)
    }
}
impl File {
    pub fn open_link(path: &Path) -> Result<Self> {
        let target = fs::read_link(path).map_err(|e| error_of(e.raw_os_error().unwrap_or(EIO) as u32, path))?;
        Ok(Self::made_up(Arc::new(Target(target.into_os_string().into_vec())), path))
    }
}

/// Apple's libarchive may return decomposed names. Use canonical composition
/// when importing them, and fold case only for file identity, never for output.
/// APFS typically treats both case and canonical variants as the same file.
pub(super) fn normalized(s: &str, fold: bool) -> String {
    if s.is_ascii() {
        return if fold { s.to_ascii_lowercase() } else { s.to_owned() };
    }
    type Text = *mut c_void;
    #[repr(C)]
    struct Range {
        location: isize,
        length: isize,
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateMutable(allocator: *const c_void, capacity: isize) -> Text;
        fn CFStringAppendCharacters(text: Text, chars: *const u16, count: isize);
        fn CFStringFold(text: Text, options: usize, locale: *const c_void);
        fn CFStringNormalize(text: Text, form: isize);
        fn CFStringGetLength(text: Text) -> isize;
        fn CFStringGetCharacters(text: Text, range: Range, chars: *mut u16);
        fn CFRelease(text: Text);
    }
    struct Owned(Text);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }
    let mut units: Vec<u16> = crate::base::heap::gather(s.encode_utf16());
    unsafe {
        let p = CFStringCreateMutable(core::ptr::null(), 0);
        if p.is_null() {
            crate::base::memory::no_memory()
        }
        let text = Owned(p);
        CFStringAppendCharacters(text.0, units.as_ptr(), units.len() as isize);
        if fold {
            CFStringFold(text.0, 1, core::ptr::null()); // kCFCompareCaseInsensitive
        }
        CFStringNormalize(text.0, 2); // kCFStringNormalizationFormC
        let length = CFStringGetLength(text.0);
        if length as usize > units.len() {
            units = crate::base::heap::filled(0, length as usize);
        }
        CFStringGetCharacters(text.0, Range { location: 0, length }, units.as_mut_ptr());
        String::from_utf16_lossy(&units[..length as usize])
    }
}

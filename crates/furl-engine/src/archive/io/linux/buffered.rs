//! Darwin uses the engine's buffered fallback. A mapped file could give
//! SIGBUS on a disk error, and the Linux signal trampoline is x86-specific.
use super::File;
use crate::Result;

pub enum Mapping {}
// The shared archive layer explicitly drops a mapping before closing its file.
impl Drop for Mapping {
    fn drop(&mut self) {
        match *self {}
    }
}
impl Mapping {
    pub fn for_writing(_: &File, _: u64, _: u64, _: bool) -> Result<Option<Self>> {
        Ok(None)
    }
    pub fn in_parts(_: &File, _: u64) -> Result<Option<Self>> {
        Ok(None)
    }
    pub fn let_go(&self, _: usize) {
        match *self {}
    }
    pub fn data(&self) -> *mut u8 {
        match *self {}
    }
    pub unsafe fn put(&self, _: u64, _: &[u8]) -> bool {
        match *self {}
    }
}
pub enum View {}
impl View {
    pub fn of(_: &File, _: u64, _: u64) -> Option<Self> {
        None
    }
    pub fn data(&self) -> *const u8 {
        match *self {}
    }
    pub fn len(&self) -> usize {
        match *self {}
    }
    pub fn is_empty(&self) -> bool {
        match *self {}
    }
}
pub fn load_soon(_: *const u8, _: usize) {}

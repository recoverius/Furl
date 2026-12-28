//! What the tool needs of the system: a terminal, Ctrl+C, and the time on the wall.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

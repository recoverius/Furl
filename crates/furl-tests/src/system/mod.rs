//! What is peculiar about the files of a system, and what tests do with them.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

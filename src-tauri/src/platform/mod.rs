//! Platform abstraction layer. Only Windows is implemented for V1.0; other
//! platforms resolve to stubs so the module tree stays portable.

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(target_os = "windows"))]
mod stub;
#[cfg(not(target_os = "windows"))]
pub use stub::*;

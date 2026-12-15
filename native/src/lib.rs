pub mod audio;
pub mod avatar;
mod classic;
#[cfg(not(target_os = "android"))]
pub mod device;
mod runtime;
mod settings;
mod speaker;
mod vad;
pub mod voice;
pub mod wake;
pub use runtime::Runtime;
#[cfg(target_os = "android")]
mod android;
#[cfg(windows)]
mod windows;

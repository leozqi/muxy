#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg_attr(target_os = "macos", path = "javascript/macos.rs")]
#[cfg_attr(target_os = "linux", path = "javascript/linux.rs")]
mod api;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod jsc;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use jsc::is_async_function_body;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn is_async_function_body(_body: &str) -> bool {
    false
}

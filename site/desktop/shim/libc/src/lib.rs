//! The handful of names the desktop uses. There are no processes in a page.
#![allow(non_camel_case_types, clippy::missing_safety_doc)]
pub type c_int = i32;
pub const SIGTERM: c_int = 15;
pub const SIGKILL: c_int = 9;
pub const EXDEV: c_int = 75;
pub unsafe fn kill(_: i32, _: c_int) -> c_int {
    -1
}

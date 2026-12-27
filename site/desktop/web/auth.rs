//! No accounts here: the lock screen opens for any password.

pub fn user() -> String {
    "visitor".into()
}
pub fn unavailable() -> Option<&'static str> {
    None
}
pub fn check(_: String) -> bool {
    true
}

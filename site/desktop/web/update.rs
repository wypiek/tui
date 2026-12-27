//! A page is always the newest version there is.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
}
impl Release {
    pub fn is_new(&self) -> bool {
        false
    }
}

pub const VERSION: &str = "@VERSION@";
pub fn program() -> std::path::PathBuf {
    "tui".into()
}
pub fn managed() -> bool {
    false
}
pub fn known() -> Option<Release> {
    None
}
pub fn look() -> Result<Release, String> {
    Err("Reload the page to get the newest version".into())
}
pub fn daily(_: std::sync::mpsc::Sender<crate::shell::Msg>) {}

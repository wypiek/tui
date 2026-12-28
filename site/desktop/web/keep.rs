//! A page is gone when it is closed, so there is nothing to leave running.

pub fn kept() -> bool {
    false
}

pub fn seen_by(_: &str, _: bool) {}

pub fn detach() -> Result<(), String> {
    Err("This one lives in a web page. The real thing can be".into())
}

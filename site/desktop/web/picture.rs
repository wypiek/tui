//! A page has no disk to put a picture on.

use crate::gfx::{Buffer, Rect};

pub fn save(_: &Buffer, _: Rect, _: &std::path::Path) -> Result<(), String> {
    Err("A web page has nowhere to put it. It works in the real thing".into())
}

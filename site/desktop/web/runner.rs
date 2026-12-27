//! There are no programs in a page for a widget to run.

use crate::widget::{State, Widget};

pub struct Run;

impl Run {
    pub fn start(_: &Widget, _: std::sync::Arc<dyn Fn() + Send + Sync>) -> Run {
        Run
    }
    pub fn state(&self) -> State {
        State { line: String::new(), error: Some("Widgets run programs, and a web page has none. They work in the real thing".into()) }
    }
    pub fn refresh(&self, _: std::time::Duration) {}
}

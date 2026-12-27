//! Only the mode flags, which the key encoder needs to compile.
pub mod term {
    bitflags::bitflags! {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct TermMode: u32 {
            const NONE = 0;
            const APP_CURSOR = 1;
            const MOUSE_REPORT_CLICK = 1 << 3;
            const SGR_MOUSE = 1 << 5;
            const MOUSE_MOTION = 1 << 6;
            const MOUSE_DRAG = 1 << 13;
            const UTF8_MOUSE = 1 << 9;
            const ALTERNATE_SCROLL = 1 << 10;
            const MOUSE_MODE = 1 << 3 | 1 << 6 | 1 << 13;
        }
    }
}

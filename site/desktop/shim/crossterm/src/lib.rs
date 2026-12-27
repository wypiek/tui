//! crossterm's event types without a terminal behind them. The page makes the events.
pub mod event {
    bitflags::bitflags! {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct KeyModifiers: u8 {
            const SHIFT = 1;
            const CONTROL = 2;
            const ALT = 4;
            const SUPER = 8;
            const HYPER = 16;
            const META = 32;
            const NONE = 0;
        }
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct KeyEventState: u8 {
            const NONE = 0;
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum KeyCode {
        Backspace, Enter, Left, Right, Up, Down, Home, End, PageUp, PageDown, Tab, BackTab, Delete, Insert,
        F(u8), Char(char), Null, Esc, CapsLock, ScrollLock, NumLock, PrintScreen, Pause, Menu, KeypadBegin,
        Modifier(ModifierKeyCode),
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ModifierKeyCode { LeftSuper, RightSuper }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum KeyEventKind { Press, Repeat, Release }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct KeyEvent { pub code: KeyCode, pub modifiers: KeyModifiers, pub kind: KeyEventKind, pub state: KeyEventState }
    impl KeyEvent {
        pub const fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
            Self { code, modifiers, kind: KeyEventKind::Press, state: KeyEventState::NONE }
        }
    }
    impl From<KeyCode> for KeyEvent {
        fn from(c: KeyCode) -> Self { Self::new(c, KeyModifiers::NONE) }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum MouseButton { Left, Right, Middle }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum MouseEventKind { Down(MouseButton), Up(MouseButton), Drag(MouseButton), Moved, ScrollDown, ScrollUp, ScrollLeft, ScrollRight }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct MouseEvent { pub kind: MouseEventKind, pub column: u16, pub row: u16, pub modifiers: KeyModifiers }
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub enum Event { FocusGained, FocusLost, Key(KeyEvent), Mouse(MouseEvent), Paste(String), Resize(u16, u16) }
}

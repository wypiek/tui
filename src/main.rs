//! TUI: a desktop environment made of text.

mod apps;
mod auth;
mod cmd;
mod config;
mod conmouse;
mod dbus;
mod gfx;
mod icons;
mod ipc;
mod keys;
mod render;
mod shell;
mod syntax;
mod sys;
mod theme;
mod ui;
mod wallpaper;

use crossterm::event::{DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use crossterm::{execute, terminal};
use shell::Msg;
use std::io::{IsTerminal, stdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;

const HELP: &str = "\
tui, a desktop environment made of text

Usage:
  tui                   start the desktop in this terminal or console
  tui FILE...           start with files or folders open
  tui ctl COMMAND       control the running desktop

Commands for ctl:
  open APP|PATH         terminal, files, editor, monitor, calendar,
                        calculator, settings, snake, help, or any path
  edit PATH             open in the editor
  run COMMAND           run in a new terminal window
  exec COMMAND          start a graphical or background program
  notify TITLE [BODY]   show a notification (--urgent to insist)
  theme NAME|next|prev
  wallpaper NAME|next|prev
  set KEY VALUE         change a setting, as in config.toml
  workspace N|next|prev, send N
  windows               list windows; activate ID brings one forward
  tile, overview, maximize, minimize, fullscreen, close, desktop
  volume +5|-5|mute, brightness +5|-5
  lock, screensaver, suspend, reboot, shutdown, logout, reload

Settings live in ~/.config/tui/config.toml.
";

static KITTY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn enter(console: bool) -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    ACTIVE.store(true, Ordering::SeqCst);
    execute!(stdout(), terminal::EnterAlternateScreen, EnableBracketedPaste, EnableFocusChange, terminal::SetTitle("TUI"))?;
    if !console {
        execute!(stdout(), EnableMouseCapture)?;
        if terminal::supports_keyboard_enhancement().unwrap_or(false) {
            KITTY.store(true, Ordering::SeqCst);
            execute!(stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES))?;
        }
    }
    Ok(())
}

/// Put the host terminal back as it was. Safe to call twice.
fn leave() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut o = stdout();
    if KITTY.load(Ordering::SeqCst) {
        let _ = execute!(o, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(o, DisableMouseCapture, DisableFocusChange, DisableBracketedPaste);
    // Default cursor shape, then the console's own palette.
    if std::env::var("TERM").as_deref() == Ok("linux") {
        let _ = execute!(o, crossterm::style::Print("\x1b]R"));
    } else {
        let _ = execute!(o, crossterm::style::Print("\x1b[0 q"));
    }
    let _ = execute!(o, terminal::LeaveAlternateScreen, crossterm::cursor::Show);
    let _ = terminal::disable_raw_mode();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => return print!("{HELP}"),
        Some("-V" | "--version") => return println!("tui {}", env!("CARGO_PKG_VERSION")),
        Some("ctl") => std::process::exit(if args.len() > 1 {
            ipc::client(args[1..].to_vec())
        } else {
            print!("{HELP}");
            2
        }),
        Some(a) if a.starts_with('-') => {
            eprintln!("tui: unknown option {a}; try tui --help");
            std::process::exit(2);
        }
        _ => {}
    }
    if !std::io::stdin().is_terminal() || !stdout().is_terminal() {
        eprintln!("tui: needs a terminal or console to run in");
        std::process::exit(1);
    }
    if std::env::var_os("TUI_SOCKET").is_some() && std::env::var_os("TUI_NESTED").is_none() {
        eprintln!("tui: already inside a TUI desktop. Set TUI_NESTED=1 to start another in here.");
        std::process::exit(1);
    }
    let open: Vec<_> = args.iter().map(|a| std::path::absolute(cmd::expand(a)).unwrap_or_else(|_| a.into())).collect();
    if let Err(e) = start(open) {
        leave();
        ipc::cleanup();
        eprintln!("tui: {e}");
        std::process::exit(1);
    }
}

fn start(open: Vec<std::path::PathBuf>) -> std::io::Result<()> {
    let console = std::env::var("TERM").as_deref() == Ok("linux");
    let (tx, rx) = channel::<Msg>();
    let hook = std::panic::take_hook();
    let main = std::thread::current().id();
    std::panic::set_hook(Box::new(move |i| {
        // A failed background job must not tear down the screen.
        if std::thread::current().id() == main {
            leave();
            ipc::cleanup();
            hook(i);
        }
    }));
    let mut sig = signal_hook::iterator::Signals::new([libc::SIGTERM, libc::SIGHUP, libc::SIGINT])?;
    let t = tx.clone();
    std::thread::spawn(move || {
        for _ in sig.forever() {
            let _ = t.send(Msg::Quit);
        }
    });
    enter(console)?;
    let (w, h) = terminal::size()?;
    let t = tx.clone();
    std::thread::spawn(move || {
        while let Ok(e) = crossterm::event::read() {
            if t.send(Msg::Input(e)).is_err() {
                return;
            }
        }
        // The terminal went away.
        let _ = t.send(Msg::Quit);
    });
    if let Err(e) = ipc::serve(tx.clone()) {
        let _ = tx.send(Msg::Notify { title: "tui ctl is unavailable".into(), body: e.to_string(), urgent: false });
    }
    dbus::serve(tx.clone());
    let r = shell::run(render::Renderer::new(render::detect_depth(), console), (w as i32, h as i32), rx, tx, open);
    leave();
    ipc::cleanup();
    r
}

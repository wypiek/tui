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
mod session;
mod shell;
mod syntax;
mod sys;
mod theme;
mod ui;
mod update;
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
  tui update            get the newest version (--check only looks)
  tui theme             list themes, and where yours are kept
  tui theme new NAME [FROM]   start a theme of your own
  tui theme add FILE|URL      add one someone made, base16 schemes included

Commands for ctl:
  open APP|PATH         terminal, files, editor, monitor, calendar, calculator,
                        settings, themes, snake, help, or any path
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
  lock, screensaver, suspend, reboot, shutdown, logout
  restart               start again with the same windows
  reload                read config.toml and your themes again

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
        Some("-V" | "--version") => return println!("tui {}", update::VERSION),
        Some("update") => std::process::exit(update::cli(&args[1..])),
        Some("theme") => std::process::exit(theme_cli(&args[1..])),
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

/// `tui theme …`. Returns the exit code.
fn theme_cli(args: &[String]) -> i32 {
    for e in theme::scan() {
        eprintln!("tui: {e}");
    }
    let made = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["list"] => {
            for n in theme::names() {
                println!("{n}{}", if theme::is_user(&n) { "  (yours)" } else { "" });
            }
            eprintln!("\nYours are kept in {}", theme::dir().display());
            return 0;
        }
        ["new", name] => theme::copy("dusk", name),
        ["new", name, from] if theme::exists(from) => theme::copy(from, name),
        ["new", _, from] => Err(format!("no theme `{from}`; tui theme lists them")),
        ["add", from] => theme_add(from),
        _ => {
            eprintln!("tui: use tui theme, tui theme new NAME [FROM], or tui theme add FILE|URL");
            return 2;
        }
    };
    match made {
        Ok(n) => {
            println!("Saved {}\nUse it with: tui ctl theme {n}", theme::file(&n).display());
            0
        }
        Err(e) => {
            eprintln!("tui: {e}");
            1
        }
    }
}

fn theme_add(from: &str) -> Result<String, String> {
    let s = if from.starts_with("https://") || from.starts_with("http://") {
        update::fetch(from)?
    } else {
        std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))?
    };
    let (d, errs) = theme::Draft::parse(&s).map_err(|e| format!("{from} is not a theme: {e}"))?;
    errs.iter().for_each(|e| eprintln!("tui: {e}"));
    if let Some(t) = theme::trouble(&d.theme()) {
        eprintln!("tui: {t}");
    }
    let file = from.split(['?', '#']).next().unwrap_or(from).rsplit('/').next().unwrap_or("");
    theme::create(file.rsplit_once('.').map_or(file, |x| x.0), &d)
}

/// Run the newest copy of this program in this one's place.
fn again() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(update::program()).env("TUI_RESTORE", "1").exec()
}

fn start(open: Vec<std::path::PathBuf>) -> std::io::Result<()> {
    // Set by a restart, and not for the programs started from here.
    let back = std::env::var_os("TUI_RESTORE").is_some();
    // SAFETY: nothing else runs yet that could read the environment.
    unsafe { std::env::remove_var("TUI_RESTORE") };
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
    let r = shell::run(render::Renderer::new(render::detect_depth(), console), (w as i32, h as i32), rx, tx, open, back);
    leave();
    ipc::cleanup();
    if r? {
        // Let the terminals hang up on their programs first.
        std::thread::sleep(std::time::Duration::from_millis(200));
        return Err(again());
    }
    Ok(())
}

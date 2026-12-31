//! TUI: a desktop environment made of text.

mod apps;
mod auth;
mod cmd;
mod config;
mod conmouse;
mod dbus;
mod games;
mod gfx;
mod hole;
mod icons;
mod ipc;
mod keep;
mod keys;
mod music;
mod picture;
mod render;
mod runner;
mod session;
mod shell;
mod steam;
mod syntax;
mod sys;
mod tape;
mod theme;
mod ui;
mod update;
mod wallpaper;
mod widget;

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
  tui attach            the same, but it can be left running: close the terminal or lose
                        the connection, and tui attach brings it back as it was
  tui ctl COMMAND       control the running desktop
  tui play FILE         play a screen recording; Q stops it
  tui update            get the newest version (--check only looks)
  tui theme             list themes, and where yours are kept
  tui theme new NAME [FROM]   start a theme of your own
  tui theme add FILE|URL      add one someone made, base16 schemes included
  tui widget            list bar widgets, and where yours are kept
  tui widget on|off NAME      put one in the bar, or take it out
  tui widget new NAME         start a widget of your own
  tui widget add FILE|URL     add one someone made, after showing it to you
  tui widget test NAME        run one once and see what it does

Commands for ctl:
  open APP|PATH         terminal, files, editor, monitor, calendar, calculator,
                        settings, themes, widgets, games, orbit, snake, help, or any path
  edit PATH             open in the editor
  run COMMAND           run in a new terminal window
  exec COMMAND          start a graphical or background program
  game NAME             play it; part of the name will do
  timer 10m [WHAT]      say when the time is up; timer off stops them
  notify TITLE [BODY]   show a notification (--urgent to insist)
  theme NAME|next|prev
  wallpaper NAME|next|prev
  widget on|off|refresh NAME
  music play|next|prev  the buttons of whatever is playing
  set KEY VALUE         change a setting, as in config.toml
  workspace N|next|prev, send N
  windows               list windows; activate ID brings one forward
  dropdown              slide a terminal down over everything, or back up
  clipboard             what you copied before, to paste again
  capture               copy or save part of the screen
  record                record the screen, or stop
  detach                leave the desktop running (started with tui attach)
  tile, overview, maximize, minimize, fullscreen, close, desktop
  volume +5|-5|mute, brightness +5|-5
  lock, screensaver, suspend, reboot, shutdown, logout
  restart               start again with the same windows
  reload                read config.toml and your themes and widgets again

Settings live in ~/.config/tui/config.toml.
";

static KITTY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn enter(console: bool) -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    // Whoever looks at a desktop left running prepares their own terminal.
    if keep::kept() {
        return Ok(());
    }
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
        Some("widget") => std::process::exit(widget_cli(&args[1..])),
        Some("attach") if args.len() == 1 => std::process::exit(attach()),
        Some("attach") => {
            eprintln!("tui: attach takes nothing after it");
            std::process::exit(2);
        }
        Some("--keeper") => std::process::exit(keep::keeper(&args[1..])),
        Some("play") if args.len() == 2 => {
            need_terminal();
            std::process::exit(tape::play(&args[1]))
        }
        Some("play") => {
            eprintln!("tui: use tui play FILE");
            std::process::exit(2);
        }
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
    not_inside();
    let again = std::env::var_os("TUI_RESTORE").is_some() || std::env::var_os("TUI_KEPT").is_some();
    // The console has no connection to lose, and its mouse needs the desktop to be on it.
    if args.is_empty() && !again && std::env::var("TERM").as_deref() != Ok("linux") && config::Config::load().0.keep_running {
        std::process::exit(attach());
    }
    let open: Vec<_> = args.iter().map(|a| std::path::absolute(cmd::expand(a)).unwrap_or_else(|_| a.into())).collect();
    if let Err(e) = start(open) {
        leave();
        ipc::cleanup();
        eprintln!("tui: {e}");
        std::process::exit(1);
    }
}

fn need_terminal() {
    if !std::io::stdin().is_terminal() || !stdout().is_terminal() {
        eprintln!("tui: needs a terminal or console to run in");
        std::process::exit(1);
    }
}

fn not_inside() {
    need_terminal();
    if std::env::var_os("TUI_SOCKET").is_some() && std::env::var_os("TUI_NESTED").is_none() {
        eprintln!("tui: already inside a TUI desktop. Set TUI_NESTED=1 to start another in here.");
        std::process::exit(1);
    }
}

fn attach() -> i32 {
    not_inside();
    keep::attach()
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

/// A file, or a web address.
fn read(from: &str) -> Result<String, String> {
    if from.starts_with("https://") || from.starts_with("http://") {
        update::fetch(from)
    } else {
        std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))
    }
}

/// The name in a path or a web address, without its folder and ending.
fn stem(from: &str) -> &str {
    let file = from.split(['?', '#']).next().unwrap_or(from).rsplit('/').next().unwrap_or("");
    file.rsplit_once('.').map_or(file, |x| x.0)
}

/// `tui widget …`. Returns the exit code.
fn widget_cli(args: &[String]) -> i32 {
    let (cfg, errs) = config::Config::load();
    let r = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["list"] => {
            errs.iter().for_each(|e| eprintln!("tui: {e}"));
            for w in widget::all() {
                println!("{} {:<12} {}{}", if cfg.widgets.contains(&w.name) { "*" } else { " " }, w.name, w.about, if w.own { "  (yours)" } else { "" });
            }
            eprintln!("\n* is in the bar. Yours are kept in {}", widget::dir().display());
            Ok(())
        }
        [what @ ("on" | "off"), name] => widget_put(&cfg, name, what == "on"),
        ["new", name] => widget::blank(name).map(|n| println!("Saved {}\nEdit it, then: tui widget on {n}", widget::file(&n).display())),
        ["add", from] => widget_add(&cfg, from),
        ["test", name] => widget_test(name),
        _ => {
            eprintln!("tui: use tui widget, or tui widget on|off|new|add|test NAME");
            return 2;
        }
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tui: {e}");
            1
        }
    }
}

fn widget_put(cfg: &config::Config, name: &str, on: bool) -> Result<(), String> {
    if on && widget::get(name).is_none() {
        return Err(format!("no widget `{name}`; tui widget lists them"));
    }
    if ipc::running().is_some() {
        let r = ipc::client(vec!["widget".into(), if on { "on" } else { "off" }.into(), name.into()]);
        return if r == 0 { Ok(()) } else { Err("the bar did not change".into()) };
    }
    let mut v = cfg.widgets.clone();
    if !on {
        v.retain(|n| n != name);
    } else if !v.iter().any(|n| n == name) {
        v.push(name.into());
    }
    config::Config::save_list("widgets", &v)
}

fn widget_add(cfg: &config::Config, from: &str) -> Result<(), String> {
    let s = read(from)?;
    let (_, errs) = widget::Widget::parse("new", &s).map_err(|e| format!("{from} is not a widget: {e}"))?;
    // A file must not be able to hide what it does behind control codes.
    println!("{}\n", s.trim_end().chars().map(|c| if c == '\n' || c == '\t' || !(c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')) { c.to_string() } else { c.escape_unicode().to_string() }).collect::<String>());
    errs.iter().for_each(|e| eprintln!("tui: {e}"));
    print!("This runs with your account, whenever TUI does. Add it? [y/N] ");
    let _ = std::io::Write::flush(&mut stdout());
    let mut a = String::new();
    let _ = std::io::stdin().read_line(&mut a);
    if !matches!(a.trim().to_lowercase().as_str(), "y" | "yes") {
        println!("Not added.");
        return Ok(());
    }
    let n = widget::create(stem(from), &s)?;
    println!("Saved {}", widget::file(&n).display());
    widget_put(cfg, &n, true)
}

fn widget_test(name: &str) -> Result<(), String> {
    let w = widget::get(name).ok_or_else(|| format!("no widget `{name}`; tui widget lists them"))?;
    if w.native {
        let n = music::look();
        return match n.error {
            Some(e) => Err(e),
            None if n.title.is_empty() => Err("nothing is playing".into()),
            None => {
                println!("{}{}", n.title, if n.playing { "" } else { " (paused)" });
                Ok(())
            }
        };
    }
    let t = std::time::Instant::now();
    let end = runner::test(&w, &mut |l| println!("{l}{}", if l.contains('\x1b') { "\x1b[0m" } else { "" }));
    match end.error {
        Some(e) => Err(e),
        None => {
            eprintln!("It took {:.1} s, and runs again {} s after that.", t.elapsed().as_secs_f32(), w.every.as_secs());
            Ok(())
        }
    }
}

fn theme_add(from: &str) -> Result<String, String> {
    let s = read(from)?;
    let (d, errs) = theme::Draft::parse(&s).map_err(|e| format!("{from} is not a theme: {e}"))?;
    errs.iter().for_each(|e| eprintln!("tui: {e}"));
    if let Some(t) = theme::trouble(&d.theme()) {
        eprintln!("tui: {t}");
    }
    theme::create(stem(from), &d)
}

/// Run the newest copy of this program in this one's place.
fn again() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    let mut c = std::process::Command::new(update::program());
    if keep::kept() {
        c.env("TUI_KEPT", keep::seen());
    }
    c.env("TUI_RESTORE", "1").exec()
}

fn start(open: Vec<std::path::PathBuf>) -> std::io::Result<()> {
    // Set by a restart, and not for the programs started from here.
    let back = std::env::var_os("TUI_RESTORE").is_some();
    // SAFETY: nothing else runs yet that could read the environment.
    unsafe { std::env::remove_var("TUI_RESTORE") };
    // Set by the keeper to the colours and kind of the first terminal looking on.
    let view = std::env::var("TUI_KEPT").ok();
    if let Some(v) = &view {
        keep::set_kept(v);
        // SAFETY: as above.
        unsafe { std::env::remove_var("TUI_KEPT") };
    }
    let console = view.as_ref().map_or(std::env::var("TERM").as_deref() == Ok("linux"), |v| v.ends_with(" 1"));
    let depth = match view.as_ref().and_then(|v| v.chars().next()) {
        Some('0') => render::Depth::True,
        Some('1') => render::Depth::C256,
        Some(_) => render::Depth::C16,
        None => render::detect_depth(),
    };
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
    if !keep::kept() && keep::running() {
        let _ = tx.send(Msg::Notify { title: "Another desktop is still running".into(), body: "Come back to it with tui attach".into(), urgent: false });
    }
    let r = shell::run(render::Renderer::new(depth, console), (w as i32, h as i32), rx, tx, open, back);
    leave();
    ipc::cleanup();
    if r? {
        // Let the terminals hang up on their programs first.
        std::thread::sleep(std::time::Duration::from_millis(200));
        return Err(again());
    }
    Ok(())
}

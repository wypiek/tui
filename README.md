<h1 align="center"><img src="docs/logo.svg" alt="TUI" width="400"></h1>

<p align="center">A Linux desktop made of text.</p>

[![A pile of letters spins up into the word TUI, with an orange cursor as the I](docs/trailer.webp)](https://github.com/wypiek/tui/raw/HEAD/site/media/trailer.mp4)

*From the trailer. Click to download all of it: 65 seconds, 18 MB, with sound.
It has flashing lights. Music: "Dancing Nihilist" (slowed) by pathetic240px.*

Windows, workspaces, a taskbar, apps, notifications and a lock screen, all drawn
in characters over moving ASCII scenery.

It runs in the terminal you already have, over SSH, on the bare Linux console
with no graphics at all, or as a session on the login screen. It is a single
7 MB program. At rest, with the scenery moving, it uses about 1% of one CPU
core and less than 10 MB of memory.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/wypiek/tui/HEAD/site/install.sh | sh
```

Then run `tui`, and make the terminal full screen.

This downloads the newest release for x86-64 or ARM64 and puts `tui` in
`~/.local/bin`. On other systems it builds from source instead, which needs git,
a C compiler and [Rust](https://rustup.rs). To read the script first, it is
[site/install.sh](site/install.sh).

| Add to the end | |
|---|---|
| `-s -- --system` | install for every user, with an entry on the login screen |
| `-s -- --source` | build it from source, even if a release fits |
| `-s -- --remove` | uninstall; your settings stay |

From a clone, `./install.sh` builds and installs what you have there, and takes
`--system` and `--remove` too.

## Update

```sh
tui update
```

Inside TUI, open Settings and go to Updates, or press `Ctrl+Space` and type
"update". It shows what is new, and offers to restart when it is done. Your
windows come back where they were.

Once a day TUI asks GitHub whether there is a new version and tells you if there
is. It sends nothing about you, and `update_check = false` turns it off.

**On version 0.1.0** there is no `tui update` yet. Run the install line again,
this one time.

<details>
<summary>Starting TUI when you log in</summary>

**From the login screen:** install with `--system` and pick TUI from the list of
sessions. It is a Wayland session: [`cage`](https://github.com/cage-kiosk/cage)
shows one terminal, full screen, with TUI in it. You need `cage` and one of
foot, ghostty, kitty or alacritty.

**From the text console:** add this to `~/.bash_profile` or `~/.zprofile`.

```sh
[ "$(tty)" = /dev/tty1 ] && exec tui
```

</details>

## Getting around

![A tour: launcher, terminal, tiling, overview, themes and wallpapers](docs/demo.gif)

Three keys are enough to start:

| Key | |
|---|---|
| `Ctrl+Space` | find anything: apps, windows, files, settings, themes, commands, or the answer to a sum |
| `Alt+Enter` | open a terminal |
| `Alt+/` | see every shortcut |

TUI remembers what is open. Log out, restart, or lose the connection, and next
time your windows are back in place, with terminals in the folders they were in.
Programs that were running in them are not started again. Turn it off with
`restore = false`.

To keep the programs running too, see [Leave it running](#leave-it-running).

The mouse works everywhere. Drag a title to move a window and an edge to resize
it, drop it on a screen edge to snap it, and right-click for menus.

<details>
<summary>The rest of the shortcuts</summary>

| Key | |
|---|---|
| `Alt+E` | files |
| `Alt+Q` | close the window |
| `Alt+Tab` | next window |
| `Alt+arrows` | focus the window in that direction |
| `Alt+Shift+arrows` | move or snap the window |
| `Ctrl+Alt+arrows` | resize it |
| `Alt+W` | window mode: move and resize with plain arrows |
| `Alt+M`, `Alt+N`, `F11` | maximise, minimise, full screen |
| `Alt+T` | tile this workspace |
| `Alt+O` | overview of all windows |
| `Alt+G` | show the desktop |
| `Alt+1` … `Alt+9` | go to a workspace; add `Shift` to send the window there |
| `Alt+V` | paste |
| `Alt+Shift+V` | what you copied before, to paste again |
| `Alt+D`, `F12` | slide a terminal down over everything, or back up |
| `Alt+Shift+S`, `Print` | copy, save or record the screen |
| `Alt+Shift+D` | leave the desktop running and go |
| `Alt+,` | settings |
| `Alt+X` | lock, log out, suspend, restart, shut down |
| `Ctrl+Alt+L` | lock |
| `Alt+\` | send every key to the program, for when it needs these itself |

</details>

## Leave it running

```sh
tui attach
```

This starts TUI so that it can outlive the terminal it is in. Close the window,
shut the laptop, or lose the SSH connection: your programs carry on. Run
`tui attach` again, from anywhere you can log in to that computer, and you are
back where you were. `Alt+Shift+D` leaves on purpose, and logging out ends it.

Two terminals can look at the same desktop at once. It takes the size of the
smaller one.

To have plain `tui` do this every time, turn on "Keep running" in Settings, on the
Session page.

## Copy, capture, record

`Alt+Shift+S` holds the screen still. Drag over the part you want, or press `Tab`
to go through the windows, then:

| Key | |
|---|---|
| `C` | copy the text in it |
| `S` | save it as a PNG, in your pictures folder |
| `R` | record the screen; click the red clock in the bar to stop |

A recording is a small text file. `tui play FILE` shows it, and so does
[asciinema](https://asciinema.org). What you copy while recording is not in it, but
everything that was on the screen is.

`Alt+Shift+V` lists the last 50 things you copied. Type to search, and press `Enter`
to paste one. The list is never written to disk and is gone when you log out.

## Apps

| App | |
|---|---|
| Terminal | full colour, mouse and scrollback; vim, tmux and htop work as usual |
| Files | previews, thumbnails, copy, cut, rename, and a trash you can undo |
| Editor | syntax highlighting, find, undo |
| Images | opens PNG, JPEG, GIF, WebP and BMP, drawn in characters |
| Monitor | processor, memory, network and processes |
| Settings | themes, scenery and behaviour, with a live preview |
| Theme maker | sliders for every colour; the whole desktop follows as you move them |

There is also a calendar, a calculator, snake and orbit, where you catch sparks
around a black hole without falling in. Anything else you run in a terminal runs in
a window here, and takes on the theme's colours.

## Games

Press `Ctrl+Space` and type "games", or just the name of a game. The library lists
what Steam has installed, the games in your system's menu, and games made of text
such as NetHack, with the one you played last at the top. `Enter` plays it.

Lutris and Heroic games are there too, once you have added them to the menu from
their own settings.

A Steam game draws its own picture, so it opens outside TUI:

| TUI runs | Games made of text | Steam and other graphical games |
|---|---|---|
| in a terminal on another desktop | yes | yes, each in its own window |
| from the login screen | yes | yes, over TUI, which is back when you quit |
| on the text console | yes | with [`gamescope`](https://github.com/ValveSoftware/gamescope) installed |
| over SSH | yes | no |

From the login screen this needs `cage` 0.3.1 or newer. Older ones crash whenever a
program that uses X11 closes, and Steam and most games do, so TUI will not start
them there. `cage -v` says which you have. With `gamescope` installed, games run
inside that instead.

While a game runs, the bar shows its name and how long you have played, the scene
holds still, and the screensaver waits. "Rest during games" in Settings turns that
off, on the Session page. `tui ctl game "portal 2"` starts one from a key or script.

## Timers

Press `Ctrl+Space` and type `timer 10m tea`. The bar counts down and TUI tells you
when it is done. `tui ctl timer 25m` does the same from a key or script, and
`tui ctl timer off` stops them all.

## Scenes and themes

![Nine scenes in nine themes](docs/scenes.png)

Any scene works in any theme.

**Scenes:** `vista` `aquarium` `city` `ocean` `aurora` `warp` `matrix` `donut`
`ember` `life` `black-hole` `plain`

**Themes:** `dusk` `tokyo-night` `catppuccin` `nord` `gruvbox` `rose-pine`
`forest` `phosphor` `amber` `dracula` `one-dark` `monokai` `kanagawa`
`everforest` `ayu` `solarized` `blueprint` `cherry` `mono` `black-hole`, and in
light: `paper` `latte` `solarized-light` `dawn`

In the `black-hole` scene the light really is bent the way gravity bends it, and a
window you close falls in.

## Make a theme

Open the theme maker with `Ctrl+Space`, "theme maker". Pick a colour and move the
sliders. The first change makes a copy, so the built-in themes stay as they are.

A theme is one small file in `~/.config/tui/themes`, named after the theme. Three
colours are enough, and the rest are worked out from them:

```toml
bg = "#1b1420"
text = "#efe6ea"
accent = "#ff7a90"
```

Or start from another theme and say what is different:

```toml
base = "nord"
accent = "#ffb454"
```

Changes show as soon as you save the file. The theme maker lists every colour you
can set, and [docs/themes.md](docs/themes.md) has their names.

| | |
|---|---|
| `tui theme new sunset nord` | start a theme called sunset from nord |
| `tui theme add FILE` | add one someone sent you; a web address works too |
| `tui ctl theme sunset` | use it |

`tui theme add` also takes [base16](https://github.com/tinted-theming/schemes)
schemes as they are, and there are hundreds of those.

## Put things in the bar

Open Settings and go to Bar, or press `Ctrl+Space` and type "bar widgets". Turn
these on and off with Enter:

| Widget | What it shows | A click |
|---|---|---|
| `music` | what is playing, with buttons; on from the start | the buttons go back, pause and skip; scroll for the volume |
| `weather` | the weather where you are, from [wttr.in](https://wttr.in), which sees your address | shows the forecast |
| `todo` | the first line of `~/todo.txt` | opens it |
| `disk` | free space | opens your home folder |
| `packages` | how many system updates are waiting | |
| `address` | this computer's address on your network | copies it |
| `utc` | the time somewhere else | |

The others are off until you turn them on. When the bar gets crowded, the ones on the
right make way first.

A widget is one small file in `~/.config/tui/widgets`. It names a command, and the
bar shows what the command prints:

```toml
about = "Unread mail"
command = "ls ~/Mail/inbox/new | wc -l"
every = "1m"
click = "run mutt"
```

Press `N` on the Bar page to start one, or `E` to change one that is there.
[docs/widgets.md](docs/widgets.md) has the rest, and some to copy.

| | |
|---|---|
| `tui widget` | list them |
| `tui widget on NAME` | put one in the bar; `off` takes it out |
| `tui widget add FILE` | add one someone sent you; a web address works too |
| `tui widget test NAME` | run one once and see what it does |

A widget can do anything you can, so `tui widget add` shows you the file and asks
first.

## Make it yours

Use the Settings app, or edit `~/.config/tui/config.toml`.
[config.example.toml](config.example.toml) lists every option.

```toml
theme = "nord"
wallpaper = "aquarium"
autostart = ["terminal", "workspace 2", "run htop", "workspace 1"]

[keys]
"alt+z" = "run htop"
"alt+shift+n" = "theme next"
```

Shortcuts and startup programs are written as commands, and the same commands
work from a script or any shell inside TUI:

```sh
tui ctl wallpaper city
tui ctl run htop
make; tui ctl notify "make: $?"
```

`tui --help` lists them all.

You may not need that last one: when a command that ran for 10 seconds or more is
done and you are looking at something else, TUI tells you. Click the message to go
there. `notify_after` changes how long, and 0 turns it off.

## Good to know

- **A shortcut does nothing.** The terminal around TUI has probably taken it.
  Turn it off there, or choose another under `[keys]`.
- **The mouse does nothing on the console.** Your user needs to be in the
  `input` group: `sudo usermod -aG input $USER`, then log in again. The console
  also has only 16 colours and simpler characters.
- **Firefox, Chrome and other graphical programs** open in their own windows
  outside TUI, and only when there is a graphical session around it. Text
  browsers such as w3m and lynx run in a TUI window. [Games](#games) has a way
  around that on the console. In a session from the login screen, `cage` older than
  0.3.1 crashes when one that uses X11 closes.
- **The lock screen** asks for your login password, but it guards the terminal
  TUI runs in, not the machine. On a console, someone can still switch to
  another one. In a window, they can use the rest of your desktop.
- **A desktop left running is gone.** It does not survive a restart of the
  computer. If yours has `KillUserProcesses=yes` in `logind.conf`, which is rare,
  logging out ends it too. There, run `loginctl enable-linger` once and start with
  `systemd-run --user --scope tui attach`.
- **Accents and emoji built from several characters** lose their extra parts in
  terminal windows.

## Development

```sh
cargo run --release
cargo test
cargo clippy --all-targets -- -D warnings
```

| Where | What |
|---|---|
| `src/shell` | the desktop: window layout, drawing, input and commands |
| `src/apps` | one file per app |
| `src/wallpaper.rs`, `src/theme.rs` | the scenes and the colours |
| `src/session.rs`, `src/update.rs` | remembering windows, and getting new versions |
| `src/widget.rs`, `src/runner.rs`, `src/widgets` | the bar's widgets, and running them |
| `src/keep.rs` | leaving the desktop running, and coming back to it |
| `src/picture.rs`, `src/tape.rs` | pictures and recordings of the screen |
| `src/music.rs` | the music widget, and talking to players |
| `src/games.rs`, `src/steam.rs` | the game library, and reading Steam's |
| `src/hole.rs` | the black hole |
| `src/render.rs` | turns each frame into the fewest bytes that change the screen |
| `site` | the web page, with the desktop itself running in it |

The web page is static, so any web server or host will do. To try it here, run
`python3 -m http.server -d site` and open <http://localhost:8000>. After
changing `src`, run `site/desktop/build.sh` to rebuild the desktop in the page;
it needs python3 and `rustup target add wasm32-wasip1`.

To publish a release, change the version in `Cargo.toml`, add a section to
[CHANGELOG.md](CHANGELOG.md) and push to `main`. GitHub builds and publishes it,
and everyone's TUI finds it within a day.

## Licence

Copyright (C) 2026 wypiek. TUI is free software under the
[GNU General Public License, version 3](LICENSE): use it, change it and share
it. If you pass on a changed version, its source has to come with it under the
same licence. It comes with no warranty.

The fonts and libraries in `site` and `src/fonts` have licences of their own, kept
next to them.
The music in the trailer belongs to pathetic240px and is not covered by the GPL.

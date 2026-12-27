<h1 align="center"><img src="docs/logo.svg" alt="TUI" width="400"></h1>

<p align="center">A Linux desktop made of text.</p>

[![A pile of letters spins up into the word TUI, with an orange cursor as the I](docs/trailer.webp)](https://github.com/wypiek/tui/raw/HEAD/site/media/trailer.mp4)

*From the trailer. Click to download all of it: 65 seconds, 18 MB, with sound.
It has flashing lights. Music: "Dancing Nihilist" (slowed) by pathetic240px.*

Windows, workspaces, a taskbar, apps, notifications and a lock screen, all drawn
in characters over moving ASCII scenery.

It runs in the terminal you already have, over SSH, on the bare Linux console
with no graphics at all, or as a session on the login screen. It is a single
6 MB program. At rest, with the scenery moving, it uses about 1% of one CPU
core and less than 10 MB of memory.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/wypiek/tui/HEAD/site/install.sh | sh
```

Then run `tui`, and make the terminal full screen.

This needs git, a C compiler and [Rust](https://rustup.rs). It builds from
source, which takes a couple of minutes, and puts `tui` in `~/.local/bin`. Run
it again to update. To read the script first, it is
[site/install.sh](site/install.sh).

| Add to the end | |
|---|---|
| `-s -- --system` | install for every user, with an entry on the login screen |
| `-s -- --remove` | uninstall either one; your settings stay |

From a clone, `./install.sh` does the same and takes `--system` and `--remove`
too.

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
| `Alt+,` | settings |
| `Alt+X` | lock, log out, suspend, restart, shut down |
| `Ctrl+Alt+L` | lock |
| `Alt+\` | send every key to the program, for when it needs these itself |

</details>

## Apps

| App | |
|---|---|
| Terminal | full colour, mouse and scrollback; vim, tmux and htop work as usual |
| Files | previews, thumbnails, copy, cut, rename, and a trash you can undo |
| Editor | syntax highlighting, find, undo |
| Images | opens PNG, JPEG, GIF, WebP and BMP, drawn in characters |
| Monitor | processor, memory, network and processes |
| Settings | themes, scenery and behaviour, with a live preview |

There is also a calendar, a calculator and snake. Anything else you run in a
terminal runs in a window here, and takes on the theme's colours.

## Scenes and themes

![Nine scenes in nine themes](docs/scenes.png)

Any scene works in any theme.

**Scenes:** `vista` `aquarium` `city` `ocean` `aurora` `warp` `matrix` `donut`
`ember` `life` `plain`

**Themes:** `dusk` `tokyo-night` `catppuccin` `nord` `gruvbox` `rose-pine`
`forest` `phosphor` `amber` `paper`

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

## Good to know

- **A shortcut does nothing.** The terminal around TUI has probably taken it.
  Turn it off there, or choose another under `[keys]`.
- **The mouse does nothing on the console.** Your user needs to be in the
  `input` group: `sudo usermod -aG input $USER`, then log in again. The console
  also has only 16 colours and simpler characters.
- **Graphical programs** open in their own windows outside TUI, and only when
  there is a graphical session around it.
- **The lock screen** asks for your login password, but it guards the terminal
  TUI runs in, not the machine. On a console, someone can still switch to
  another one. In a window, they can use the rest of your desktop.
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
| `src/render.rs` | turns each frame into the fewest bytes that change the screen |
| `site` | the web page, with the desktop itself running in it |

The web page is static, so any web server or host will do. To try it here, run
`python3 -m http.server -d site` and open <http://localhost:8000>. After
changing `src`, run `site/desktop/build.sh` to rebuild the desktop in the page;
it needs python3 and `rustup target add wasm32-wasip1`.

## Licence

Copyright (C) 2026 wypiek. TUI is free software under the
[GNU General Public License, version 3](LICENSE): use it, change it and share
it. If you pass on a changed version, its source has to come with it under the
same licence. It comes with no warranty.

The fonts and libraries in `site` have licences of their own, kept next to them.
The music in the trailer belongs to pathetic240px and is not covered by the GPL.

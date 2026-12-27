# TUI

A Linux desktop environment made of text. Real windows, workspaces, apps,
notifications and a lock screen, drawn in characters over animated ASCII
scenery. It runs in any terminal, on the bare Linux console, over SSH, or as
the session you pick on the login screen.

![A tour: launcher, terminal, tiling, overview, themes and wallpapers](docs/demo.gif)

It is one 6 MB program. At rest, with the wallpaper moving, it uses about 1% of
one CPU core and 8 MB of memory.

## Install

You need Rust ([rustup.rs](https://rustup.rs)).

```sh
git clone https://github.com/wypiek/tui && cd tui
./install.sh        # puts tui in ~/.local/bin
tui
```

`./install.sh --system` installs for everyone and adds TUI to the login screen.
That entry needs [`cage`](https://github.com/cage-kiosk/cage) and one of foot,
ghostty, kitty or alacritty. `./install.sh --remove` undoes either.

To get TUI whenever you log in on the first text console, add this to
`~/.bash_profile` or `~/.zprofile`:

```sh
[ "$(tty)" = /dev/tty1 ] && exec tui
```

## Three keys

| Key | |
|---|---|
| `Ctrl+Space` | find anything: apps, windows, files, settings, themes, sums, commands |
| `Alt+Enter` | open a terminal |
| `Alt+/` | see every shortcut |

The mouse works throughout. Drag titles to move, edges to resize, and drop a
window on a screen edge to snap it. Right-click for menus.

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

## What's inside

- **Terminal**: full colour, mouse, scrollback, and vim, tmux or htop as usual
- **Files**: previews, image thumbnails, copy, cut, rename, and trash with undo
- **Editor**: highlighting, find, undo
- **Image viewer**, **system monitor**, **calendar**, **calculator**,
  **settings** with live preview, and **snake**
- Notifications from other programs, a screensaver, and volume and brightness
  controls

## Scenes and themes

![Nine wallpapers in nine themes](docs/scenes.png)

Eleven wallpapers: `vista` `aquarium` `city` `ocean` `aurora` `warp` `matrix`
`donut` `ember` `life` `plain`. Ten themes: `dusk` `tokyo-night` `catppuccin`
`nord` `gruvbox` `rose-pine` `forest` `phosphor` `amber` `paper`. Any scene
works in any theme, and programs in terminal windows take on its colours.

## Settings

Use the Settings app, or edit `~/.config/tui/config.toml`.
[config.example.toml](config.example.toml) lists every option. Shortcuts,
launcher entries, startup programs and scripts all use the same commands:

```toml
autostart = ["terminal", "workspace 2", "run htop", "workspace 1"]

[keys]
"alt+z" = "run htop"
"alt+shift+n" = "theme next"
```

```sh
tui ctl notify "Build finished" "All green"
tui ctl wallpaper aquarium
make; tui ctl notify "make: $?"
```

`tui --help` lists them all.

## Good to know

- **Shortcuts that do nothing** are usually taken by the terminal around TUI.
  Turn them off there, or choose others under `[keys]`.
- **On the bare console** TUI uses 16 colours and simpler characters. The mouse
  needs your user in the `input` group: `sudo usermod -aG input $USER`.
- **The lock screen** checks your login password. It guards the terminal TUI
  runs in, not the machine: on a console someone can still switch to another
  one, and in a window they can use the rest of your desktop.
- **Graphical programs** need a graphical session around TUI. They open in
  their own windows, outside it.
- **Combining accents** and emoji built from several characters lose their extra
  parts in terminal windows.

## The web page

`site/` is a static page with the desktop itself running in it: open it through
any web server, or put the folder on any host. `site/install.sh` is the script
behind its install command. After changing `src`, run `site/desktop/build.sh` to
rebuild `site/tui.wasm`; it needs the `wasm32-wasip1` target and python3.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

`src/shell` is the desktop: window layout, drawing, input and commands.
`src/apps` has one file per app, `src/wallpaper.rs` the scenes, `src/theme.rs`
the colours, and `src/render.rs` turns each frame into the fewest bytes that
change the screen.

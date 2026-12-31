# Changes

The newest section is what `tui update` shows, so keep it short and plain.

## 0.5.0

- A black hole: the `black-hole` scene bends light the way gravity does, and a window you
  close falls in. There is a theme to go with it, and they work apart too.
- Games: one list of your Steam games, the ones in the system's menu, and text games such
  as NetHack. Pick one and press Enter. While it runs, the desktop holds still. In a
  session from the login screen, Steam needs `cage` 0.3.1 or newer.
- Orbit, a small game: catch the sparks, and stay out of the hole.
- Timers: press Ctrl+Space and type `timer 10m tea`. The bar counts down.

## 0.4.0

- Leave it running. Start with `tui attach`, then close the terminal or lose the
  connection, and everything carries on. `tui attach` brings it back, from any
  computer you log in from. Turn on "Keep running" in Settings and plain `tui` does it.
- A terminal on call: Alt+D slides one down over any workspace, and back up.
- Clipboard history: Alt+Shift+V lists the last 50 things you copied. It is kept in
  memory only.
- Alt+Shift+S or Print Screen picks part of the screen, to copy as text or save as a
  picture. It can also record the screen, and `tui play` shows a recording.
- When a command that took a while is done and you are looking elsewhere, TUI says so.
  Clicking a notification now takes you to the window it came from.

## 0.3.0

- Music control in the bar: what is playing, with buttons for back, pause and next.
  It works with music players and browsers, and shows only while there is something
  to control. `tui ctl music play`, `next` and `prev` do the same from a key or script.
- Widgets for the bar: the weather, your to-do list, free space,
  waiting system updates and more. Turn them on in Settings, on the new Bar page.
- Make your own widget: a small file that runs a command and shows what it prints.
- `tui widget add` takes a widget someone else made, and shows it to you first.

## 0.2.0

- Your windows come back. TUI remembers what was open, where, and in which folder.
- `tui update` gets the newest version. Settings has an Updates page too.
- Ready-made downloads, so Rust is no longer needed to install.
- 13 more themes: dracula, one-dark, monokai, kanagawa, everforest, ayu, solarized,
  blueprint, cherry, mono, latte, solarized-light and dawn.
- Theme maker: make a theme with sliders and watch the whole desktop change.
- Themes are small files you can share. Base16 schemes can be added as they are.

## 0.1.0

- The first version.

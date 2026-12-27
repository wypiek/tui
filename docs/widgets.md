# Widget files

A widget is a file in `~/.config/tui/widgets`, such as `mail.toml` for a widget called
`mail`. Name it with small letters, digits and dashes. A file with the name of a
built-in widget replaces it, and deleting the file brings the original back. `music` is
the one widget with no file, because its buttons are part of TUI.

| Name | What it does | If you leave it out |
|---|---|---|
| `command` | the shell command to run, in your home folder | it has to be there |
| `every` | how long to wait before running it again: `"30s"`, `"10m"`, `"1h"` | `"10s"` |
| `click` | what a click does | runs the command again |
| `up`, `down` | what scrolling over it does | nothing |
| `width` | the most columns it may take, up to 100 | `30` |
| `about` | a sentence for the list in Settings | nothing |
| `needs` | programs it cannot do without, with spaces between them | nothing |

Clicks and scrolling are written in the same words as key bindings, such as
`"run htop"` or `"open ~/Downloads"`. `click = "copy"` copies what the widget shows.
After a click the command runs again, so the bar keeps up.

## What it shows

The bar shows the last line the command printed.

- **Printing nothing hides it.** That suits things you only want to see when there is
  something to see.
- **A command that keeps running is left to run.** Each new line replaces the last, and
  an empty line hides the widget. This is the best way to follow something that changes
  at odd times. If the command ends, it starts again after `every`.
- **Colours** are the usual terminal ones, and follow the theme: `printf '\033[31mhot'`.
- **When it fails**, the Bar page in Settings says why. `tui widget test NAME` runs it
  once and shows you everything.

From a script, `tui ctl widget refresh NAME` makes one look again right away.

## Some to copy

Processor temperature, red when it is hot:

```toml
command = '''
awk '{ t = $1 / 1000; if (t > 80) printf "\033[31m"; printf "%d°C\n", t }' /sys/class/thermal/thermal_zone0/temp
'''
```

The branch of the project you are working on:

```toml
command = "git -C ~/code/project branch --show-current"
every = "5s"
click = "run cd ~/code/project && git log"
```

Whether a server answers, shown only when it does not:

```toml
command = "ping -c1 -W3 example.com >/dev/null || printf '\\033[31mserver down\\n'"
every = "1m"
```

Another city's time:

```toml
command = "TZ=Asia/Tokyo date '+Tokyo %H:%M'"
every = "5s"
```

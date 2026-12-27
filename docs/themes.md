# Theme files

A theme is a file in `~/.config/tui/themes`, such as `sunset.toml` for a theme called
`sunset`. Name it with small letters, digits and dashes. Colours are written as
`"#ff7a90"` or `"#f79"`. A file with the name of a built-in theme replaces it.

`base` names a built-in theme to start from. Whatever you leave out comes from there,
or is worked out from the colours you did set.

| Name | What it colours | If you leave it out, without a base |
|---|---|---|
| `bg` | Background | a dark violet |
| `text` | Text | near white or near black, to suit the background |
| `accent` | Accent: the focused window, buttons, keys in hints | dusk or paper, whichever suits the background |
| `accent2` | Second accent: the workspace you are on, borders | worked out from the accent |
| `surface` | Bars and inputs | between background and text |
| `sel` | Selected row | background with some accent |
| `muted` | Quiet text | between background and text, as faint as can be read |
| `border` | Lines | between background and text |
| `sky_top` | Sky, top | background, darker (or lighter, in light themes) |
| `sky_mid` | Sky, middle | background with some accent |
| `sky_low` | Sky, low | background with more accent |
| `horizon` | Horizon | the accent |
| `red` | Red: errors, and red in terminals | dusk or paper, whichever suits the background |
| `green` | Green: good news, and green in terminals | dusk or paper, whichever suits the background |
| `yellow` | Yellow: warnings, and yellow in terminals | dusk or paper, whichever suits the background |
| `blue` | Blue | dusk or paper, whichever suits the background |
| `magenta` | Magenta | dusk or paper, whichever suits the background |
| `cyan` | Cyan | dusk or paper, whichever suits the background |
| `black` | Black | the text, or a step towards it |
| `white` | White | the text, or a step towards it |
| `bright_red` | Bright red | the plain one, a little closer to the text |
| `bright_green` | Bright green | the plain one, a little closer to the text |
| `bright_yellow` | Bright yellow | the plain one, a little closer to the text |
| `bright_blue` | Bright blue | the plain one, a little closer to the text |
| `bright_magenta` | Bright magenta | the plain one, a little closer to the text |
| `bright_cyan` | Bright cyan | the plain one, a little closer to the text |
| `bright_black` | Bright black | the text, or a step towards it |
| `bright_white` | Bright white | the text, or a step towards it |

A theme counts as light when its background is bright. TUI warns you when it adds a
theme whose text is hard to read, and the theme maker shows it for each colour.

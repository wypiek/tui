//! Colour themes. Every surface, app and wallpaper takes its colours from here.
//! People add their own as small files; see `Draft`.

use crate::gfx::Rgb;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::SystemTime;

#[derive(Clone)]
pub struct Theme {
    pub light: bool,
    /// Window background.
    pub bg: Rgb,
    /// Raised background: bars, inputs, sidebars.
    pub surface: Rgb,
    /// Selected rows.
    pub sel: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
    pub accent2: Rgb,
    pub good: Rgb,
    pub warn: Rgb,
    pub bad: Rgb,
    /// Wallpaper gradient from the top of the sky to the horizon.
    pub sky: [Rgb; 4],
    pub ansi: [Rgb; 16],
}

struct Spec {
    name: &'static str,
    light: bool,
    /// bg, surface, sel, text, muted, border, accent, accent2
    ui: [u32; 8],
    sky: [u32; 4],
    /// black red green yellow blue magenta cyan white, then the bright set
    ansi: [u32; 16],
}

const SPECS: &[Spec] = &[
    Spec {
        name: "dusk",
        light: false,
        ui: [0x17131f, 0x221c2d, 0x3a2e48, 0xeee4dc, 0x9287a0, 0x4a3f5a, 0xffa56b, 0xc78bff],
        sky: [0x0d0a18, 0x261a3d, 0x6b3358, 0xf08a5d],
        ansi: [
            0x221c2d, 0xf0657a, 0x8fcf8a, 0xf5c469, 0x82a6f0, 0xc78bff, 0x6fd0c5, 0xd8ccd0, 0x6d6280, 0xff8b98,
            0xaee5a4, 0xffdb8f, 0xa6c1ff, 0xdcb2ff, 0x99e8de, 0xfff6ee,
        ],
    },
    Spec {
        name: "tokyo-night",
        light: false,
        ui: [0x1a1b26, 0x24283b, 0x33405f, 0xc0caf5, 0x737aa2, 0x3b4261, 0x7aa2f7, 0xbb9af7],
        sky: [0x0c0d14, 0x1b2142, 0x3a3d7c, 0x7dcfff],
        ansi: [
            0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6, 0x565f89, 0xff899d,
            0xb3e07f, 0xf5c57e, 0x92b4ff, 0xcbb0ff, 0x9adbff, 0xe3e8ff,
        ],
    },
    Spec {
        name: "catppuccin",
        light: false,
        ui: [0x1e1e2e, 0x292a3d, 0x45475a, 0xcdd6f4, 0x8f94b0, 0x4b4d63, 0xcba6f7, 0x89dceb],
        sky: [0x11111b, 0x25203d, 0x5a4478, 0xf5c2e7],
        ansi: [
            0x313244, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de, 0x6c7086, 0xf7a3ba,
            0xbbecb7, 0xfbeac3, 0xa6c7fc, 0xf8d4ee, 0xb0eae0, 0xe6ebfa,
        ],
    },
    Spec {
        name: "nord",
        light: false,
        ui: [0x2e3440, 0x3b4252, 0x4c566a, 0xe5e9f0, 0x8d99b3, 0x4f5a70, 0x88c0d0, 0xa3be8c],
        sky: [0x1c212b, 0x2b3a4f, 0x3f6a7e, 0x8fbcbb],
        ansi: [
            0x3b4252, 0xd0707b, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xd8dee9, 0x6b7790, 0xe08790,
            0xb8d1a3, 0xf3d9a4, 0x9ab8d6, 0xc9a5c2, 0x9fd3e0, 0xf4f6fa,
        ],
    },
    Spec {
        name: "gruvbox",
        light: false,
        ui: [0x282828, 0x353230, 0x504945, 0xebdbb2, 0xa89984, 0x5a524c, 0xfabd2f, 0x8ec07c],
        sky: [0x161616, 0x35241c, 0x7a3b1d, 0xfe8019],
        ansi: [
            0x3c3836, 0xf2594b, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xd5c4a1, 0x7c6f64, 0xff7a6b,
            0xcfd250, 0xffd062, 0x9fc0b3, 0xe6a2b5, 0xa9d698, 0xfbf1c7,
        ],
    },
    Spec {
        name: "rose-pine",
        light: false,
        ui: [0x191724, 0x26233a, 0x403d52, 0xe0def4, 0x908caa, 0x45415c, 0xebbcba, 0x9ccfd8],
        sky: [0x0f0d17, 0x1f1d35, 0x31748f, 0xebbcba],
        ansi: [
            0x26233a, 0xeb6f92, 0x5fa58f, 0xf6c177, 0x6aa9c4, 0xc4a7e7, 0x9ccfd8, 0xd0cee6, 0x6e6a86, 0xf28dab,
            0x7cc0aa, 0xfbd199, 0x8ac2da, 0xd7c0f2, 0xb8e0e7, 0xf3f1ff,
        ],
    },
    Spec {
        name: "forest",
        light: false,
        ui: [0x1a211d, 0x242e28, 0x3a4d41, 0xdbe5d5, 0x8b9d8f, 0x42544a, 0xb5d686, 0xe3b56b],
        sky: [0x0c1210, 0x14302a, 0x2f6450, 0xe3c678],
        ansi: [
            0x2b3630, 0xe07a5f, 0x9ccc74, 0xe3b56b, 0x7fb4c4, 0xc79bc2, 0x7ac7a8, 0xc9d4c4, 0x66786b, 0xf0977e,
            0xb5e08f, 0xf2cb88, 0x9ccddb, 0xddb6d8, 0x99dcc0, 0xf2f7ee,
        ],
    },
    Spec {
        name: "phosphor",
        light: false,
        ui: [0x08110b, 0x0e1c13, 0x1a3a25, 0x8df5a5, 0x4c9a62, 0x235236, 0x5dff8a, 0xc8ffd2],
        sky: [0x030704, 0x08200f, 0x11572a, 0x5dff8a],
        ansi: [
            0x0e1c13, 0xe8a24e, 0x5dff8a, 0xd8f07a, 0x57c9a0, 0x9fdc9a, 0x7af5d0, 0x8df5a5, 0x3c7a4e, 0xffbe6e,
            0x92ffb0, 0xeaff9c, 0x7fe5c0, 0xc0f5bb, 0xa6ffe4, 0xe0ffe7,
        ],
    },
    Spec {
        name: "amber",
        light: false,
        ui: [0x140d05, 0x20160a, 0x43300f, 0xffc46b, 0xa97a35, 0x5a401a, 0xffa31a, 0xffe0a8],
        sky: [0x080501, 0x271704, 0x6e3f06, 0xffa31a],
        ansi: [
            0x20160a, 0xff7043, 0xd9c04a, 0xffb52e, 0xd49a5a, 0xf0906a, 0xe8c98a, 0xffc46b, 0x7d5a26, 0xff9068,
            0xf0da6a, 0xffcb62, 0xe8b67c, 0xffae8c, 0xf7dfae, 0xfff0d4,
        ],
    },
    Spec {
        name: "dracula",
        light: false,
        ui: [0x282a36, 0x343746, 0x44475a, 0xf8f8f2, 0x8b93b8, 0x4d5066, 0xbd93f9, 0xff79c6],
        sky: [0x15161e, 0x2b2547, 0x6b3f7a, 0xff79c6],
        ansi: [
            0x343746, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xd9dae6, 0x6b78ad, 0xff7b7b,
            0x7dffa3, 0xffffa5, 0xd6acff, 0xff9ce2, 0xa9f3ff, 0xffffff,
        ],
    },
    Spec {
        name: "one-dark",
        light: false,
        ui: [0x282c34, 0x31363f, 0x3e4451, 0xc8ccd4, 0x8b929e, 0x474d59, 0x61afef, 0xc678dd],
        sky: [0x14161a, 0x222c3d, 0x3f5f86, 0xe5c07b],
        ansi: [
            0x3b4048, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf, 0x6b7280, 0xf0808a,
            0xaed891, 0xf2d191, 0x82c3f7, 0xd894ec, 0x74ccd7, 0xe6e9ef,
        ],
    },
    Spec {
        name: "monokai",
        light: false,
        ui: [0x272822, 0x33342c, 0x49483e, 0xf8f8f2, 0xa09c84, 0x55544a, 0xa6e22e, 0xfd971f],
        sky: [0x141510, 0x2a2b1c, 0x6b3350, 0xf92672],
        ansi: [
            0x3a3b33, 0xf9447f, 0xa6e22e, 0xe6db74, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xd8d8d0, 0x75715e, 0xff6b9d,
            0xbff25a, 0xf3ea96, 0x8fe5f5, 0xc4a1ff, 0xbdf7ef, 0xf9f8f5,
        ],
    },
    Spec {
        name: "kanagawa",
        light: false,
        ui: [0x1f1f28, 0x2a2a37, 0x363c55, 0xdcd7ba, 0x8a8980, 0x45455a, 0x7e9cd8, 0xe6a07a],
        sky: [0x10101a, 0x1f2438, 0x43436c, 0xffa066],
        ansi: [
            0x2a2a37, 0xe46876, 0x98bb6c, 0xe6c384, 0x7e9cd8, 0xa68fc9, 0x7fb4ca, 0xc8c093, 0x727169, 0xff7a7e,
            0xa9cc7c, 0xf0d49b, 0x9cb4e6, 0xb8a4d8, 0x9ccbdc, 0xf2ecd0,
        ],
    },
    Spec {
        name: "everforest",
        light: false,
        ui: [0x2d353b, 0x374047, 0x475258, 0xddd1b6, 0x93a098, 0x4f5b58, 0xa7c080, 0xe69875],
        sky: [0x181d20, 0x273630, 0x4b6652, 0xdbbc7f],
        ansi: [
            0x3d484d, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xc5baa0, 0x7a8478, 0xf0969a,
            0xbcd298, 0xe9cf97, 0x9acfc8, 0xe3b2c9, 0x9dd3a9, 0xece3cc,
        ],
    },
    Spec {
        name: "ayu",
        light: false,
        ui: [0x1f2430, 0x2a3040, 0x3a4358, 0xd0ceca, 0x8a9199, 0x424b5e, 0xffcc66, 0x73d0ff],
        sky: [0x10131a, 0x1c2536, 0x3e5675, 0xffad66],
        ansi: [
            0x2b3242, 0xf28779, 0xd5ff80, 0xffd173, 0x73d0ff, 0xdfbfff, 0x95e6cb, 0xc7c7c7, 0x686f7a, 0xff9e91,
            0xe2ffa3, 0xffe09b, 0x9bdfff, 0xead2ff, 0xb3f0dc, 0xf3f4f5,
        ],
    },
    Spec {
        name: "solarized",
        light: false,
        ui: [0x002b36, 0x073642, 0x0f4a59, 0xc3cfcf, 0x7f979c, 0x23525e, 0x2fb0a5, 0xcf9f12],
        sky: [0x001a22, 0x003644, 0x0f5f6b, 0xe0672f],
        ansi: [
            0x073642, 0xe8605c, 0x9aad0e, 0xc99b0c, 0x46a3e6, 0xe36aa6, 0x35b3a9, 0xb3c0c0, 0x586e75, 0xff8580,
            0xb4c634, 0xe0b63a, 0x72bcf2, 0xf08fbf, 0x5ccdc3, 0xf3f0e2,
        ],
    },
    Spec {
        name: "blueprint",
        light: false,
        ui: [0x0f2742, 0x17335a, 0x2a4f7d, 0xe3eefb, 0x8fabc9, 0x35587f, 0x8fd0ff, 0xffd479],
        sky: [0x081729, 0x10305a, 0x2c669f, 0xbfe3ff],
        ansi: [
            0x17335a, 0xff8f87, 0x9be3b0, 0xffd479, 0x8fd0ff, 0xd3b8ff, 0x8ee6e0, 0xc8d9ec, 0x5f7fa3, 0xffaca6,
            0xb8f0c8, 0xffe3a3, 0xb3e0ff, 0xe2d0ff, 0xb0f2ed, 0xffffff,
        ],
    },
    Spec {
        name: "cherry",
        light: false,
        ui: [0x1e1216, 0x2b1a20, 0x4a2833, 0xf2e1e1, 0xa3868c, 0x5a3a43, 0xff6f8b, 0xf2b880],
        sky: [0x10080b, 0x2e1220, 0x7a2440, 0xff9a76],
        ansi: [
            0x2b1a20, 0xff6f8b, 0xb7c98a, 0xf2b880, 0xa9a4dc, 0xe79bc4, 0x93c9c0, 0xdccaca, 0x7d5f67, 0xff93a8,
            0xcddca4, 0xf9cfa3, 0xc4c0ee, 0xf3b8d6, 0xb0ddd6, 0xfff4f4,
        ],
    },
    Spec {
        name: "mono",
        light: false,
        ui: [0x101010, 0x1b1b1b, 0x333333, 0xe6e6e6, 0x8c8c8c, 0x404040, 0xffffff, 0xb0b0b0],
        sky: [0x050505, 0x161616, 0x3a3a3a, 0xd0d0d0],
        ansi: [
            0x1b1b1b, 0xd98c8c, 0xa8c9a8, 0xd6c9a0, 0xa5b6cc, 0xc2aecb, 0xa6c6c6, 0xcfcfcf, 0x6e6e6e, 0xe8a8a8,
            0xc2dcc2, 0xe6dcb9, 0xc0cde0, 0xd6c5de, 0xc0dada, 0xffffff,
        ],
    },
    Spec {
        name: "black-hole",
        light: false,
        ui: [0x07060a, 0x131017, 0x33221f, 0xf4e9db, 0x92877f, 0x40342f, 0xffb35c, 0x86c5ff],
        sky: [0x030204, 0x0d0a14, 0x6e2a10, 0xffae5a],
        ansi: [
            0x131017, 0xf0665a, 0x9ccf86, 0xffc46b, 0x7fb2ff, 0xcf9bff, 0x7fd3e0, 0xdccfc2, 0x6e625c, 0xff8a7c,
            0xb9e5a4, 0xffd995, 0xa8ccff, 0xe0bcff, 0xa6e7f0, 0xfff5e8,
        ],
    },
    Spec {
        name: "paper",
        light: true,
        ui: [0xf7f3ea, 0xece6d8, 0xd9d2f0, 0x2d2a35, 0x77706a, 0xbdb4a4, 0x5a48c2, 0xc2552d],
        sky: [0xdfe8ee, 0xe9e6e0, 0xf3dcc6, 0xe59d74],
        ansi: [
            0x2d2a35, 0xb8323c, 0x3f7a3a, 0x94690a, 0x2f5fb8, 0x8a3fa0, 0x1f7a80, 0x6b645c, 0x8a8278, 0xd0454f,
            0x4f9148, 0xab7c18, 0x4574d0, 0xa055b6, 0x2f9299, 0x2d2a35,
        ],
    },
    Spec {
        name: "latte",
        light: true,
        ui: [0xeff1f5, 0xe2e5ec, 0xc9d3f0, 0x40435c, 0x676a80, 0xb4b8c8, 0x7a2fe0, 0xb84a08],
        sky: [0xdce6f5, 0xe6e3f2, 0xf2d5d5, 0xea9a7a],
        ansi: [
            0x40435c, 0xc50e35, 0x2c761e, 0x965f08, 0x1a5ce0, 0x9a34b2, 0x11696e, 0x6c6f85, 0x8c8fa1, 0xd9274c,
            0x3a8a2b, 0xad7212, 0x3a78f5, 0xb04cc8, 0x1f8288, 0x40435c,
        ],
    },
    Spec {
        name: "solarized-light",
        light: true,
        ui: [0xfdf6e3, 0xf2ead2, 0xdfe3cf, 0x34474f, 0x6a7a7b, 0xc9c2aa, 0x1a6fab, 0xb8440f],
        sky: [0xe6efe9, 0xf3ecd8, 0xf5d9b0, 0xe08a5a],
        ansi: [
            0x34474f, 0xc42a28, 0x5f7000, 0x8f6c00, 0x1a6fab, 0xb52a70, 0x1b7d75, 0x6a7a7b, 0x93a1a1, 0xd94340,
            0x728500, 0xa67f08, 0x2a86c8, 0xcc4287, 0x26948b, 0x34474f,
        ],
    },
    Spec {
        name: "dawn",
        light: true,
        ui: [0xfaf4ed, 0xf2e9e1, 0xe4d9e6, 0x3f3b59, 0x6c6886, 0xc9c0c2, 0xa4485f, 0x286983],
        sky: [0xd9e6ea, 0xece4e6, 0xf6d9cf, 0xd98a7b],
        ansi: [
            0x3f3b59, 0xa83f5c, 0x3f7d6a, 0xa8690f, 0x286983, 0x7f629c, 0x347f8b, 0x79758f, 0x9893a5, 0xbf5873,
            0x52917e, 0xbe7f28, 0x3b7f9b, 0x9478b1, 0x48949f, 0x3f3b59,
        ],
    },
];

/// Themes from `~/.config/tui/themes`, by name.
static USER: RwLock<Vec<(String, Theme)>> = RwLock::new(vec![]);

fn build(s: &Spec) -> Theme {
    let u = s.ui.map(Rgb::hex);
    let ansi = s.ansi.map(Rgb::hex);
    Theme {
        light: s.light,
        bg: u[0],
        surface: u[1],
        sel: u[2],
        text: u[3],
        muted: u[4],
        border: u[5],
        accent: u[6],
        accent2: u[7],
        good: ansi[2],
        warn: ansi[3],
        bad: ansi[1],
        sky: s.sky.map(Rgb::hex),
        ansi,
    }
}

fn builtin(name: &str) -> Option<Theme> {
    SPECS.iter().find(|s| s.name == name).map(build)
}

pub fn builtin_names() -> Vec<&'static str> {
    SPECS.iter().map(|s| s.name).collect()
}

/// The themes TUI comes with, then your own.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = SPECS.iter().map(|s| s.name.to_string()).collect();
    v.extend(USER.read().unwrap().iter().map(|u| u.0.clone()).filter(|n| !SPECS.iter().any(|s| s.name == n)));
    v
}

pub fn exists(name: &str) -> bool {
    SPECS.iter().any(|s| s.name == name) || is_user(name)
}

/// One of your own, which can be changed.
pub fn is_user(name: &str) -> bool {
    USER.read().unwrap().iter().any(|u| u.0 == name)
}

/// Look a theme up by name, falling back to the default one. Yours win over ours.
pub fn get(name: &str) -> Theme {
    USER.read().unwrap().iter().find(|u| u.0 == name).map(|u| u.1.clone()).or_else(|| builtin(name)).unwrap_or_else(|| build(&SPECS[0]))
}

// ── your own ────────────────────────────────────────────────────────────────

/// Every colour a theme file can set, with the words the theme maker uses.
pub const KEYS: &[(&str, &str)] = &[
    ("bg", "Background"),
    ("text", "Text"),
    ("accent", "Accent"),
    ("accent2", "Second accent"),
    ("surface", "Bars and inputs"),
    ("sel", "Selected row"),
    ("muted", "Quiet text"),
    ("border", "Lines"),
    ("sky_top", "Sky, top"),
    ("sky_mid", "Sky, middle"),
    ("sky_low", "Sky, low"),
    ("horizon", "Horizon"),
    ("red", "Red"),
    ("green", "Green"),
    ("yellow", "Yellow"),
    ("blue", "Blue"),
    ("magenta", "Magenta"),
    ("cyan", "Cyan"),
    ("black", "Black"),
    ("white", "White"),
    ("bright_red", "Bright red"),
    ("bright_green", "Bright green"),
    ("bright_yellow", "Bright yellow"),
    ("bright_blue", "Bright blue"),
    ("bright_magenta", "Bright magenta"),
    ("bright_cyan", "Bright cyan"),
    ("bright_black", "Bright black"),
    ("bright_white", "Bright white"),
];

pub const ANSI: [&str; 16] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "bright_black", "bright_red", "bright_green", "bright_yellow", "bright_blue",
    "bright_magenta", "bright_cyan", "bright_white",
];
pub const SKY: [&str; 4] = ["sky_top", "sky_mid", "sky_low", "horizon"];

/// What a theme file says. Colours it leaves out come from `base`, or are worked
/// out from the ones it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub base: Option<String>,
    pub set: BTreeMap<&'static str, Rgb>,
}

pub fn parse_color(s: &str) -> Option<Rgb> {
    let h = s.trim().trim_start_matches('#').trim_start_matches("0x");
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => u32::from_str_radix(h, 16).ok().map(Rgb::hex),
        3 => u32::from_str_radix(&h.chars().flat_map(|c| [c, c]).collect::<String>(), 16).ok().map(Rgb::hex),
        _ => None,
    }
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// How far apart two colours are to read, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let l = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
    let (a, b) = (l(a) + 0.05, l(b) + 0.05);
    if a > b { a / b } else { b / a }
}

/// Hue in degrees, saturation and lightness from 0 to 1.
pub fn to_hsl(c: Rgb) -> [f32; 3] {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (hi - lo, (hi + lo) / 2.0);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let h = if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h * 60.0, (d / (1.0 - (2.0 * l - 1.0).abs())).min(1.0), l]
}

pub fn from_hsl([h, s, l]: [f32; 3]) -> Rgb {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Rgb(f(0.0), f(8.0), f(4.0))
}

/// Move from `bg` towards `ink` until the result can be read on `bg`.
fn readable(bg: Rgb, ink: Rgb, from: f32, need: f32) -> Rgb {
    (0..).map(|i| from + i as f32 * 0.05).take_while(|t| *t < 1.0).map(|t| bg.mix(ink, t)).find(|c| contrast(*c, bg) >= need).unwrap_or(ink)
}

impl Draft {
    /// Read a theme file, or a base16 scheme. Problems that can be worked around
    /// come back as text.
    pub fn parse(s: &str) -> Result<(Draft, Vec<String>), String> {
        if let Some(d) = base16(s) {
            return Ok((d, vec![]));
        }
        let t: toml::Table = s.parse().map_err(|e: toml::de::Error| {
            let line = e.span().map(|r| s[..r.start.min(s.len())].lines().count().max(1)).unwrap_or(1);
            format!("line {line}: {}", e.message())
        })?;
        let (mut d, mut errs) = (Draft::default(), vec![]);
        for (k, v) in t {
            let Some(v) = v.as_str() else {
                errs.push(format!("{k} needs text in quotes"));
                continue;
            };
            if k == "base" {
                if builtin(v).is_some() { d.base = Some(v.into()) } else { errs.push(format!("base must be one of {}", builtin_names().join(", "))) }
            } else if let Some((key, _)) = KEYS.iter().find(|x| x.0 == k) {
                match parse_color(v) {
                    Some(c) => drop(d.set.insert(key, c)),
                    None => errs.push(format!("{k}: `{v}` is not a colour like #ffa56b")),
                }
            } else {
                errs.push(format!("there is no colour called `{k}`"));
            }
        }
        if d.set.is_empty() && d.base.is_none() {
            return Err(errs.into_iter().next().unwrap_or_else(|| "it sets no colours".into()));
        }
        Ok((d, errs))
    }

    /// Fill in everything the file leaves out.
    pub fn theme(&self) -> Theme {
        let get = |k: &str| self.set.get(k).copied();
        let start = self.base.as_deref().and_then(builtin);
        let bg = get("bg").or(start.as_ref().map(|t| t.bg)).unwrap_or(Rgb::hex(0x17131f));
        let light = bg.luma() > 0.5;
        // Without a base, borrow the colours that carry meaning from a theme of ours.
        let near = start.clone().unwrap_or_else(|| builtin(if light { "paper" } else { "dusk" }).expect("ours"));
        let text = get("text").unwrap_or(if start.is_some() { near.text } else if light { Rgb::hex(0x2a2830) } else { Rgb::hex(0xeae6e2) });
        let accent = get("accent").unwrap_or(near.accent);
        // A colour follows the ones it was made from when those change.
        let auto = |k: &str, from: &[&str], base: Rgb, make: &dyn Fn() -> Rgb| get(k).unwrap_or_else(|| if start.is_none() || from.iter().any(|f| get(f).is_some()) { make() } else { base });
        let (ink, mark) = (["bg", "text"], ["bg", "accent"]);
        let surface = auto("surface", &ink, near.surface, &|| bg.mix(text, 0.06));
        let sel = auto("sel", &mark, near.sel, &|| [0.26, 0.2, 0.14, 0.08].map(|t| bg.mix(accent, t)).into_iter().find(|c| contrast(text, *c) >= 5.0).unwrap_or(surface));
        let mut ansi = near.ansi;
        if start.is_none() {
            (ansi[0], ansi[7], ansi[8], ansi[15]) = if light { (text, bg.mix(text, 0.7), bg.mix(text, 0.5), text) } else { (surface, bg.mix(text, 0.85), bg.mix(text, 0.45), text) };
        }
        for (i, k) in ANSI.iter().enumerate() {
            if let Some(c) = get(k) {
                ansi[i] = c;
                // The bright one follows, unless it has its own.
                if (1..7).contains(&i) {
                    ansi[i + 8] = c.mix(text, 0.25);
                }
            }
        }
        let deep = if light { Rgb::hex(0xffffff) } else { Rgb::hex(0) };
        let sky = [bg.mix(deep, 0.45), bg.mix(accent, 0.12), bg.mix(accent, 0.38), accent];
        Theme {
            light,
            bg,
            surface,
            sel,
            text,
            muted: auto("muted", &ink, near.muted, &|| readable(bg, text, 0.5, 4.0)),
            border: auto("border", &ink, near.border, &|| bg.mix(text, 0.22)),
            accent,
            accent2: auto("accent2", &[], near.accent2, &|| {
                let [h, s, l] = to_hsl(accent);
                let c = from_hsl([h + 150.0, s * 0.8, l]);
                (0..10).map(|i| c.mix(text, i as f32 * 0.1)).find(|c| contrast(*c, bg) >= 3.0).unwrap_or(text)
            }),
            good: ansi[2],
            warn: ansi[3],
            bad: ansi[1],
            sky: std::array::from_fn(|i| auto(SKY[i], &mark, near.sky[i], &|| sky[i])),
            ansi,
        }
    }
}

/// Colours that are hard to tell apart, in words.
pub fn trouble(t: &Theme) -> Option<String> {
    [("The text is", t.text, 4.5), ("The accent is", t.accent, 2.5), ("Quiet text is", t.muted, 2.5)]
        .into_iter()
        .find(|(_, c, need)| contrast(*c, t.bg) < *need)
        .map(|(what, ..)| format!("{what} hard to read on the background"))
}

/// A base16 or base24 scheme, the format hundreds of published themes come in.
fn base16(s: &str) -> Option<Draft> {
    let mut b = [None; 16];
    for l in s.lines() {
        let Some((k, v)) = l.split_once(':') else { continue };
        if let Some(i) = k.trim().trim_matches('"').strip_prefix("base").filter(|i| i.len() == 2).and_then(|i| usize::from_str_radix(i, 16).ok()).filter(|i| *i < 16) {
            b[i] = parse_color(v.split(" #").next().unwrap_or(v).trim().trim_matches(['"', '\'', ',']));
        }
    }
    let c: Vec<Rgb> = b.into_iter().collect::<Option<_>>()?;
    let mut d = Draft { base: None, set: [("bg", 0), ("surface", 1), ("text", 5), ("accent", 13), ("accent2", 14), ("red", 8), ("yellow", 10), ("green", 11), ("cyan", 12), ("blue", 13), ("magenta", 14)].map(|(k, i)| (k, c[i])).into() };
    // Some of these are too faint for the jobs they get here. Ours are worked out instead.
    if contrast(c[2], c[5]) >= 4.5 && contrast(c[2], c[0]) > 1.15 {
        d.set.insert("sel", c[2]);
    }
    if contrast(c[3], c[0]) >= 3.0 {
        d.set.insert("muted", c[3]);
    }
    Some(d)
}

pub fn dir() -> PathBuf {
    crate::config::dir().join("themes")
}

pub fn file(name: &str) -> PathBuf {
    dir().join(format!("{name}.toml"))
}

/// Turn any text into a name for a theme.
pub fn slug(s: &str) -> String {
    let s: String = s.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect()
}

/// `name`, or `name-2` and so on when it is taken.
pub fn free_name(name: &str) -> String {
    let name = Some(slug(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "mine".into());
    let taken = |n: &str| exists(n) || file(n).exists();
    if taken(&name) { (2..).map(|i| format!("{name}-{i}")).find(|n| !taken(n)).unwrap() } else { name }
}

/// Read your theme files again. Returns what is wrong with them.
pub fn scan() -> Vec<String> {
    let (mut v, mut errs) = (vec![], vec![]);
    for p in std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
        let Some(name) = p.file_stem().and_then(|n| n.to_str()).map(String::from) else { continue };
        if slug(&name) != name {
            errs.push(format!("Theme {name}: name the file with small letters, digits and dashes"));
            continue;
        }
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| Draft::parse(&s)) {
            Ok((d, e)) => {
                errs.extend(e.into_iter().map(|e| format!("Theme {name}: {e}")));
                v.push((name, d.theme()));
            }
            Err(e) => {
                errs.push(format!("Theme {name}: {e}"));
                // Half-typed files keep the colours they had.
                if let Some(old) = USER.read().unwrap().iter().find(|u| u.0 == name) {
                    v.push(old.clone());
                }
            }
        }
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    *USER.write().unwrap() = v;
    errs.sort();
    errs
}

/// When the theme files last changed, to notice edits from anywhere.
pub fn stamp(name: &str) -> [Option<SystemTime>; 2] {
    [dir(), file(name)].map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn write(p: &Path, s: &str) -> Result<(), String> {
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let tmp = real.with_extension("tmp");
    std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(&tmp, s)).and_then(|_| std::fs::rename(&tmp, &real)).map_err(|e| e.to_string())
}

/// Save a new theme file under a free name, and return the name.
pub fn create(name: &str, d: &Draft) -> Result<String, String> {
    let name = free_name(name);
    let mut s = String::from("# A theme for TUI. Changes show as soon as you save.\n# Leave a colour out and it is worked out from the others.\n\n");
    if let Some(b) = &d.base {
        s += &format!("base = \"{b}\"\n");
    }
    for (k, _) in KEYS {
        if let Some(c) = d.set.get(k) {
            s += &format!("{k} = \"{}\"\n", hex(*c));
        }
    }
    write(&file(&name), &s)?;
    scan();
    Ok(name)
}

/// A copy of any theme to start from: yours are copied, ours become the base.
pub fn copy(from: &str, name: &str) -> Result<String, String> {
    let d = if is_user(from) { load(from)? } else { Draft { base: Some(from.into()), set: Default::default() } };
    create(name, &d)
}

pub fn load(name: &str) -> Result<Draft, String> {
    std::fs::read_to_string(file(name)).map_err(|e| e.to_string()).and_then(|s| Draft::parse(&s)).map(|d| d.0)
}

/// Bring a theme file up to date with a draft, leaving comments alone.
pub fn save(name: &str, d: &Draft) -> Result<(), String> {
    let p = file(name);
    let s = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut doc: toml_edit::DocumentMut = s.parse().map_err(|_| format!("{name}.toml has a mistake in it; fix it first"))?;
    let want = d.base.iter().map(|b| ("base", b.clone())).chain(d.set.iter().map(|(k, c)| (*k, hex(*c))));
    let want: BTreeMap<&str, String> = want.collect();
    for k in std::iter::once("base").chain(KEYS.iter().map(|k| k.0)) {
        match want.get(k) {
            Some(v) if doc.get(k).and_then(|i| i.as_str()) != Some(v) => {
                let mut val = toml_edit::Value::from(v.as_str());
                if let Some(toml_edit::Item::Value(o)) = doc.get(k) {
                    *val.decor_mut() = o.decor().clone();
                }
                doc[k] = toml_edit::Item::Value(val);
            }
            None => drop(doc.remove(k)),
            _ => {}
        }
    }
    write(&p, &doc.to_string())?;
    scan();
    Ok(())
}

pub fn rename(from: &str, to: &str) -> Result<String, String> {
    let to = slug(to);
    if to.is_empty() || to == from {
        return Ok(from.into());
    }
    if exists(&to) || file(&to).exists() {
        return Err(format!("There is already a theme called {to}"));
    }
    std::fs::rename(file(from), file(&to)).map_err(|e| e.to_string())?;
    scan();
    Ok(to)
}

pub fn remove(name: &str) -> Result<(), String> {
    std::fs::remove_file(file(name)).map_err(|e| e.to_string())?;
    scan();
    Ok(())
}

impl Theme {
    /// Resolve an xterm 256-colour index. 0-15 come from the theme.
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let l = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb(l(i / 36), l(i / 6 % 6), l(i % 6))
            }
            _ => {
                let v = 8 + (i - 232) * 10;
                Rgb(v, v, v)
            }
        }
    }
    /// What shadows and modal backdrops fade towards.
    pub fn shade(&self) -> Rgb {
        if self.light { Rgb::hex(0x8d8574) } else { Rgb(0, 0, 0) }
    }
    /// Text colour that stays readable on top of `bg`.
    pub fn on(&self, bg: Rgb) -> Rgb {
        let (dark, light) = (Rgb::hex(0x15121a), Rgb::hex(0xfaf6f0));
        if contrast(dark, bg) >= contrast(light, bg) { dark } else { light }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_readable() {
        for n in names() {
            let t = get(&n);
            assert!(contrast(t.text, t.bg) > 7.0, "{n}: text on bg");
            assert!(contrast(t.text, t.sel) > 4.5, "{n}: text on selection {}", contrast(t.text, t.sel));
            assert!(contrast(t.muted, t.bg) > 3.5, "{n}: muted on bg {}", contrast(t.muted, t.bg));
            assert!(contrast(t.accent, t.bg) > 4.0, "{n}: accent on bg {}", contrast(t.accent, t.bg));
            assert!(contrast(t.on(t.accent), t.accent) > 4.5, "{n}: text on accent");
        }
    }

    #[test]
    fn cube_indices_match_xterm() {
        let t = get("dusk");
        assert_eq!(t.indexed(16), Rgb(0, 0, 0));
        assert_eq!(t.indexed(231), Rgb(255, 255, 255));
        assert_eq!(t.indexed(196), Rgb(255, 0, 0));
        assert_eq!(t.indexed(255), Rgb(238, 238, 238));
    }

    #[test]
    fn three_colours_make_a_readable_theme() {
        for s in ["bg = \"#1d1f2b\"\ntext = \"#e6e1d8\"\naccent = \"#ff9e64\"", "bg = \"#fffaf0\"\ntext = \"#222\"\naccent = \"#0050a0\"", "accent = \"#ff0088\"", "base = \"nord\"\nbg = \"#101418\""] {
            let (d, e) = Draft::parse(s).unwrap();
            assert!(e.is_empty(), "{e:?}");
            let t = d.theme();
            assert_eq!(trouble(&t), None, "{s}");
            assert!(contrast(t.text, t.sel) >= 4.5 && contrast(t.muted, t.bg) >= 3.5, "{s}");
            assert_eq!(t.light, s.contains("fffaf0"));
        }
    }

    #[test]
    fn a_base_alone_changes_nothing() {
        let t = Draft { base: Some("nord".into()), set: Default::default() }.theme();
        let n = get("nord");
        assert_eq!((t.bg, t.sel, t.muted, t.accent2, t.sky, t.ansi), (n.bg, n.sel, n.muted, n.accent2, n.sky, n.ansi));
    }

    #[test]
    fn mistakes_are_named_and_skipped() {
        let (d, e) = Draft::parse("bg = \"#102030\"\naccent = \"orange\"\nbackground = \"#fff\"\nbase = \"nope\"").unwrap();
        assert_eq!((d.set.len(), e.len()), (1, 3), "{e:?}");
        assert!(Draft::parse("bg = ").unwrap_err().contains("line 1"));
        assert!(Draft::parse("").is_err());
    }

    #[test]
    fn base16_schemes_import() {
        let c = ["1d2021", "3c3836", "504945", "665c54", "bdae93", "d5c4a1", "ebdbb2", "fbf1c7", "fb4934", "fe8019", "fabd2f", "b8bb26", "8ec07c", "83a598", "d3869b", "d65d0e"];
        let s: String = c.iter().enumerate().map(|(i, c)| format!("  base{i:02X}: \"#{c}\" # note\n")).collect();
        let t = Draft::parse(&format!("system: \"base16\"\nname: \"Gruvbox\"\npalette:\n{s}")).unwrap().0.theme();
        assert_eq!((t.bg, t.accent, t.bad), (Rgb::hex(0x1d2021), Rgb::hex(0x83a598), Rgb::hex(0xfb4934)));
        assert_eq!(trouble(&t), None);
    }

    #[test]
    fn hsl_goes_both_ways() {
        for c in [0xffa56b, 0x17131f, 0x00ff00, 0x808080, 0xffffff, 0x123456] {
            assert!(from_hsl(to_hsl(Rgb::hex(c))).dist(Rgb::hex(c)) < 12, "{c:x}");
        }
    }

    #[test]
    fn names_are_safe_for_files() {
        assert_eq!(slug("  My Théme / v2! "), "my-th-me-v2");
        assert_eq!(slug("../../etc"), "etc");
    }
}

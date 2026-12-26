//! Colour themes. Every surface, app and wallpaper takes its colours from here.

use crate::gfx::Rgb;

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
        name: "paper",
        light: true,
        ui: [0xf7f3ea, 0xece6d8, 0xd9d2f0, 0x2d2a35, 0x77706a, 0xbdb4a4, 0x5a48c2, 0xc2552d],
        sky: [0xdfe8ee, 0xe9e6e0, 0xf3dcc6, 0xe59d74],
        ansi: [
            0x2d2a35, 0xb8323c, 0x3f7a3a, 0x94690a, 0x2f5fb8, 0x8a3fa0, 0x1f7a80, 0x6b645c, 0x8a8278, 0xd0454f,
            0x4f9148, 0xab7c18, 0x4574d0, 0xa055b6, 0x2f9299, 0x2d2a35,
        ],
    },
];

pub fn names() -> Vec<&'static str> {
    SPECS.iter().map(|s| s.name).collect()
}

pub fn exists(name: &str) -> bool {
    SPECS.iter().any(|s| s.name == name)
}

/// Look a theme up by name, falling back to the default one.
pub fn get(name: &str) -> Theme {
    let s = SPECS.iter().find(|s| s.name == name).unwrap_or(&SPECS[0]);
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
        if bg.luma() > 0.55 { Rgb::hex(0x15121a) } else { Rgb::hex(0xfaf6f0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let lin = |v: u8| {
            let c = v as f32 / 255.0;
            if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        let l = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
        let (a, b) = (l(a) + 0.05, l(b) + 0.05);
        if a > b { a / b } else { b / a }
    }

    #[test]
    fn every_theme_is_readable() {
        for n in names() {
            let t = get(n);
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
}

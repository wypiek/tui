//! The colours that go with the two-letter app badges.

use crate::gfx::Rgb;
use crate::theme::Theme;

/// The colour an app goes by in title bars, the bar and the launcher.
pub fn hue(badge: &str, th: &Theme) -> Rgb {
    match badge {
        ">_" => th.good,
        "~/" => th.warn,
        "≡/" => th.ansi[4],
        "▂▆" => th.ansi[6],
        "31" => th.bad,
        "+=" => th.accent,
        "╧╤" => th.accent2,
        "~o" => th.good,
        "+:" => th.ansi[5],
        "@." => th.warn,
        " ?" => th.ansi[4].mix(th.accent2, 0.5),
        "##" => th.ansi[5],
        "%%" => th.accent,
        _ => th.accent2,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_badge_is_two_cells() {
        for a in crate::apps::BUILTIN {
            assert_eq!(crate::gfx::text_width(a.icon), 2, "{}", a.id);
        }
    }
}

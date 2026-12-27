//! A clock and a month, side by side when there is room.

use super::{App, Cx, Mouse};
use crate::gfx::*;
use crate::ui::hints;
use chrono::{Datelike, Days, Local, Months, NaiveDate, Timelike};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};

pub struct Calendar {
    day: NaiveDate,
    grid: (i32, i32, NaiveDate),
    minute: u32,
}

impl Calendar {
    pub fn new() -> Calendar {
        let d = Local::now().date_naive();
        Calendar { day: d, grid: (0, 0, d), minute: 99 }
    }
}

pub fn clock(h24: bool) -> String {
    Local::now().format(if h24 { "%H:%M" } else { "%-I:%M" }).to_string()
}

impl App for Calendar {
    fn title(&self) -> String {
        "Calendar".into()
    }
    fn icon(&self) -> &'static str {
        "31"
    }
    fn size(&self) -> (i32, i32) {
        (60, 14)
    }
    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        let now = Local::now();
        let today = now.date_naive();
        let wide = b.w >= 54;
        let gx = if wide { b.w - 31 } else { (b.w - 28) / 2 };
        if wide {
            let s = clock(cx.config.clock_24h);
            let w = big_width(&s);
            let x = ((gx - w) / 2).max(1);
            big_text(b, x, 3, &s, |px, _| th.accent.mix(th.accent2, px as f32 / w as f32));
            let r = Rect::new(0, 0, gx, b.h);
            // Seconds as a line that fills over the minute.
            meter(b, x, 7, w, now.second() as f32 / 59.0, th.accent, th.surface);
            b.text_center(r, 9, &now.format("%A").to_string(), Style::fg(th.text).bold());
            b.text_center(r, 10, &now.format("%-d %B %Y").to_string(), Style::fg(th.muted));
            b.vline(gx - 1, 1, b.h - 2, '│', Style::fg(th.border));
        }
        let r = Rect::new(gx, 0, 29, b.h);
        b.text_center(r, 1, &self.day.format("%B %Y").to_string(), Style::fg(th.accent).bold());
        for (i, d) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
            b.text(gx + 1 + i as i32 * 4, 3, d, Style::fg(th.muted));
        }
        let first = self.day.with_day(1).unwrap();
        let start = first - Days::new(first.weekday().num_days_from_monday() as u64);
        self.grid = (gx, 4, start);
        for i in 0..42 {
            let d = start + Days::new(i);
            let (x, y) = (gx + 1 + (i % 7) as i32 * 4, 4 + (i / 7) as i32);
            let same = d.month() == self.day.month();
            let st = if d == today {
                Style::fg(th.on(th.accent)).on(th.accent).bold()
            } else if d == self.day {
                Style::fg(th.text).on(th.sel)
            } else if !same {
                Style::fg(th.border)
            } else if d.weekday().number_from_monday() > 5 {
                Style::fg(th.accent2)
            } else {
                Style::fg(th.text)
            };
            b.text(x, y, &format!("{:>2}", d.day()), st);
        }
        let y = b.h - 1;
        let days = (self.day - today).num_days();
        let rel = match days {
            0 => "today".to_string(),
            1 => "tomorrow".into(),
            -1 => "yesterday".into(),
            n if n > 0 => format!("in {n} days"),
            n => format!("{} days ago", -n),
        };
        b.text_center(r, 11, &format!("Week {}, {rel}", self.day.iso_week().week()), Style::fg(th.muted));
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        hints(b, 1, y, b.w - 2, &[("Arrows", "day"), ("PgUp PgDn", "month"), ("T", "today")], th);
    }
    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        let d = self.day;
        self.day = match k.code {
            KeyCode::Left => d - Days::new(1),
            KeyCode::Right => d + Days::new(1),
            KeyCode::Up => d - Days::new(7),
            KeyCode::Down => d + Days::new(7),
            KeyCode::PageUp => d - Months::new(1),
            KeyCode::PageDown => d + Months::new(1),
            KeyCode::Char('t') | KeyCode::Home => Local::now().date_naive(),
            KeyCode::Esc | KeyCode::Char('q') => {
                *cx.close = true;
                d
            }
            _ => d,
        };
    }
    fn mouse(&mut self, m: Mouse, _cx: &mut Cx) {
        match m.kind {
            MouseEventKind::ScrollUp => self.day = self.day - Months::new(1),
            MouseEventKind::ScrollDown => self.day = self.day + Months::new(1),
            MouseEventKind::Down(MouseButton::Left) => {
                let (gx, gy, start) = self.grid;
                let (c, r) = ((m.x - gx).div_euclid(4), m.y - gy);
                if (0..7).contains(&c) && (0..6).contains(&r) {
                    self.day = start + Days::new((r * 7 + c) as u64);
                }
            }
            _ => {}
        }
    }
    fn poll(&mut self, _cx: &mut Cx) -> bool {
        let m = Local::now().second();
        std::mem::replace(&mut self.minute, m) != m
    }
    fn fps(&self) -> u32 {
        1
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("calendar", None))
    }
}

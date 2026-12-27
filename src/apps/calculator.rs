//! Calculator: type an expression, see the answer as you go.

use super::{App, Cursor, Cx, Mouse};
use crate::cmd::Cmd;
use crate::gfx::*;
use crate::render::CursorShape;
use crate::ui::{Input, hints};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use std::collections::HashMap;

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    vars: &'a HashMap<String, f64>,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(c);
        self.i += hit as usize;
        hit
    }
    fn expr(&mut self) -> Result<f64, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("too deeply nested".into());
        }
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                v += self.term()?;
            } else if self.eat('-') || self.eat('−') {
                v -= self.term()?;
            } else {
                self.depth -= 1;
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        loop {
            match self.peek() {
                Some('*') if self.s.get(self.i + 1) != Some(&'*') => {
                    self.i += 1;
                    v *= self.unary()?;
                }
                Some('×' | '·') => {
                    self.i += 1;
                    v *= self.unary()?;
                }
                Some('/' | '÷') => {
                    self.i += 1;
                    let d = self.unary()?;
                    if d == 0.0 {
                        return Err("cannot divide by zero".into());
                    }
                    v /= d;
                }
                Some('%') if self.s.get(self.i + 1..).is_some_and(|r| r.iter().find(|c| !c.is_whitespace()).is_some_and(|c| c.is_alphanumeric() || *c == '(')) => {
                    self.i += 1;
                    let d = self.unary()?;
                    if d == 0.0 {
                        return Err("cannot divide by zero".into());
                    }
                    v %= d;
                }
                // 2pi, 3(4+1)
                Some(c) if c.is_alphabetic() || c == '(' || c.is_ascii_digit() && self.s[..self.i].iter().rev().find(|c| !c.is_whitespace()) == Some(&')') => v *= self.unary()?,
                _ => return Ok(v),
            }
        }
    }
    fn unary(&mut self) -> Result<f64, String> {
        if self.eat('-') || self.eat('−') {
            self.depth += 1;
            if self.depth > 100 {
                return Err("too deeply nested".into());
            }
            let v = self.unary()?;
            self.depth -= 1;
            return Ok(-v);
        }
        if self.eat('+') {
            return self.power();
        }
        self.power()
    }
    fn power(&mut self) -> Result<f64, String> {
        let mut v = self.atom()?;
        loop {
            if self.eat('!') {
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                    return Err("factorial needs a whole number up to 170".into());
                }
                v = (1..=v as u64).map(|x| x as f64).product();
            } else if self.peek() == Some('%') && !self.s.get(self.i + 1..).is_some_and(|r| r.iter().find(|c| !c.is_whitespace()).is_some_and(|c| c.is_alphanumeric() || *c == '(')) {
                self.i += 1;
                v /= 100.0;
            } else {
                break;
            }
        }
        let stars = self.peek() == Some('*') && self.s.get(self.i + 1) == Some(&'*');
        if stars {
            self.i += 1;
        }
        if stars || self.peek() == Some('^') {
            self.i += 1;
            v = v.powf(self.unary()?);
        }
        Ok(v)
    }
    fn atom(&mut self) -> Result<f64, String> {
        let Some(c) = self.peek() else { return Err("unfinished".into()) };
        if self.eat('(') {
            let v = self.expr()?;
            if !self.eat(')') && self.peek().is_some() {
                return Err("missing )".into());
            }
            return Ok(v);
        }
        if c.is_ascii_digit() || c == '.' {
            let st = self.i;
            if c == '0' {
                let radix = match self.s.get(self.i + 1) {
                    Some('x') => 16,
                    Some('b') => 2,
                    Some('o') => 8,
                    _ => 0,
                };
                if radix > 0 {
                    self.i += 2;
                    let a = self.i;
                    while self.s.get(self.i).is_some_and(|c| c.is_digit(radix)) {
                        self.i += 1;
                    }
                    let t: String = self.s[a..self.i].iter().collect();
                    return u64::from_str_radix(&t, radix).map(|v| v as f64).map_err(|_| "unfinished".into());
                }
            }
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == '.' || *c == '_') {
                self.i += 1;
            }
            // 1e9, 2.5e-3
            if self.s.get(self.i).is_some_and(|c| *c == 'e' || *c == 'E') {
                let k = self.i + 1 + self.s.get(self.i + 1).is_some_and(|c| *c == '-' || *c == '+') as usize;
                if self.s.get(k).is_some_and(|c| c.is_ascii_digit()) {
                    self.i = k;
                    while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                        self.i += 1;
                    }
                }
            }
            let t: String = self.s[st..self.i].iter().filter(|c| **c != '_').collect();
            return t.parse().map_err(|_| format!("{t} is not a number"));
        }
        if c.is_alphabetic() || c == 'π' || c == '√' {
            let st = self.i;
            self.i += 1;
            if c != 'π' && c != '√' {
                while self.s.get(self.i).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                    self.i += 1;
                }
            }
            let n: String = self.s[st..self.i].iter().collect();
            if let Some(v) = self.vars.get(&n) {
                return Ok(*v);
            }
            match n.as_str() {
                "pi" | "π" => return Ok(std::f64::consts::PI),
                "tau" => return Ok(std::f64::consts::TAU),
                "e" => return Ok(std::f64::consts::E),
                _ => {}
            }
            if self.peek() != Some('(') && n != "√" {
                return Err(format!("{n} is not defined"));
            }
            let mut args = vec![];
            if self.eat('(') {
                loop {
                    args.push(self.expr()?);
                    if !self.eat(',') {
                        break;
                    }
                }
                if !self.eat(')') && self.peek().is_some() {
                    return Err("missing )".into());
                }
            } else {
                args.push(self.atom()?);
            }
            let a = args[0];
            return Ok(match (n.as_str(), args.len()) {
                ("sqrt" | "√", 1) => a.sqrt(),
                ("cbrt", 1) => a.cbrt(),
                ("sin", 1) => a.sin(),
                ("cos", 1) => a.cos(),
                ("tan", 1) => a.tan(),
                ("asin", 1) => a.asin(),
                ("acos", 1) => a.acos(),
                ("atan", 1) => a.atan(),
                ("ln", 1) => a.ln(),
                ("log", 1) => a.log10(),
                ("log2", 1) => a.log2(),
                ("exp", 1) => a.exp(),
                ("abs", 1) => a.abs(),
                ("floor", 1) => a.floor(),
                ("ceil", 1) => a.ceil(),
                ("round", 1) => a.round(),
                ("deg", 1) => a.to_degrees(),
                ("rad", 1) => a.to_radians(),
                ("min", _) => args.iter().cloned().fold(f64::INFINITY, f64::min),
                ("max", _) => args.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                _ => return Err(format!("no function {n} with {} arguments", args.len())),
            });
        }
        Err(format!("did not expect {c}"))
    }
}

pub fn eval(s: &str, vars: &HashMap<String, f64>) -> Result<f64, String> {
    let c: Vec<char> = s.chars().collect();
    let mut p = Parser { s: &c, i: 0, vars, depth: 0 };
    let v = p.expr()?;
    match p.peek() {
        Some(c) => Err(format!("did not expect {c}")),
        None if v.is_nan() => Err("no real answer".into()),
        None => Ok(v),
    }
}

pub fn format(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "∞".into() } else { "-∞".into() };
    }
    if v.abs() >= 1e15 || v.abs() < 1e-6 {
        let s = format!("{v:.9e}");
        let (m, e) = s.split_once('e').unwrap();
        return format!("{}e{e}", if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m });
    }
    let s = format!("{v:.10}");
    // Round away binary noise such as 0.30000000000000004.
    let digits = (14 - v.abs().log10().floor() as i32).clamp(0, 10) as usize;
    let s = if digits < 10 { format!("{v:.digits$}") } else { s };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// `1234567.5` as `1,234,567.5`.
fn grouped(s: &str) -> String {
    if s.contains(['e', '∞']) {
        return s.into();
    }
    let (sign, r) = s.strip_prefix('-').map(|r| ("-", r)).unwrap_or(("", s));
    let (int, frac) = r.split_once('.').map(|(a, b)| (a, format!(".{b}"))).unwrap_or((r, String::new()));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{frac}")
}

pub struct Calculator {
    input: Input,
    vars: HashMap<String, f64>,
    history: Vec<(String, f64)>,
    pick: Option<usize>,
    screen: Option<Cursor>,
    keys: Vec<(Rect, &'static str)>,
}

const KEYPAD: [[&str; 5]; 4] = [["7", "8", "9", "/", "("], ["4", "5", "6", "*", ")"], ["1", "2", "3", "-", "^"], ["0", ".", "%", "+", "="]];

impl Calculator {
    pub fn new() -> Calculator {
        Calculator { input: Input::default(), vars: HashMap::from([("ans".to_string(), 0.0)]), history: vec![], pick: None, screen: None, keys: vec![] }
    }

    /// Split `name = expression`.
    fn assign(s: &str) -> (Option<String>, &str) {
        if let Some((n, e)) = s.split_once('=') {
            let n = n.trim();
            if n.chars().next().is_some_and(char::is_alphabetic) && n.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return (Some(n.into()), e);
            }
        }
        (None, s)
    }

    fn enter(&mut self, cx: &mut Cx) {
        let t = self.input.text.trim().to_string();
        if t.is_empty() {
            return;
        }
        let (name, e) = Self::assign(&t);
        if let Ok(v) = eval(e, &self.vars) {
            self.vars.insert("ans".into(), v);
            if let Some(n) = name {
                self.vars.insert(n, v);
            }
            self.history.push((t, v));
            self.input.clear();
            self.pick = None;
            cx.cmd(Cmd::Copy(format(v)));
        }
    }

    fn press(&mut self, k: &str, cx: &mut Cx) {
        if k == "=" {
            return self.enter(cx);
        }
        // An operator on an empty line continues from the last answer.
        if self.input.text.is_empty() && "+-*/^%".contains(k) && k != "-" && !self.history.is_empty() {
            self.input.insert("ans ");
        }
        self.input.insert(k);
    }
}

impl App for Calculator {
    fn title(&self) -> String {
        "Calculator".into()
    }
    fn icon(&self) -> &'static str {
        "+="
    }
    fn size(&self) -> (i32, i32) {
        (46, 22)
    }
    fn render(&mut self, b: &mut Buffer, cx: &mut Cx) {
        let th = cx.theme;
        b.fill(b.area(), th.bg);
        self.keys.clear();
        let pad = if b.h >= 18 && b.w >= 30 { 8 } else { 0 };
        let foot = b.h - 1 - pad;
        let entry = foot - 6;
        let shown = self.history.iter().rev().take((entry - 1).max(0) as usize).enumerate();
        for (i, (e, v)) in shown {
            let y = entry - 1 - i as i32;
            if self.pick == Some(self.history.len() - 1 - i) {
                b.tint(Rect::new(1, y, b.w - 2, 1), th.sel);
            }
            let r = b.text_right(b.w - 2, y, &grouped(&format(*v)), Style::fg(th.text));
            b.text_max(2, y, r - 4, e, Style::fg(th.muted));
        }
        if self.history.is_empty() && entry > 2 {
            b.text_center(b.area(), entry / 2, "Try  2^10,  15% * 80,  r = 4", Style::fg(th.muted));
        }
        b.hline(1, entry, b.w - 2, '─', Style::fg(th.border));
        b.text(2, entry + 1, "=", Style::fg(th.accent).bold());
        let c = self.input.draw(b, 4, entry + 1, b.w - 6, Style::fg(th.text));
        self.screen = Some((c, entry + 1, CursorShape::Bar));
        let t = self.input.text.trim();
        let live = if t.is_empty() { self.history.last().map(|h| Ok(h.1)) } else { Some(eval(Self::assign(t).1, &self.vars)) };
        match live {
            Some(Ok(v)) => {
                let s = grouped(&format(v));
                let w = big_width(&s);
                if w <= b.w - 4 && !s.contains('∞') {
                    big_text(b, b.w - 2 - w, entry + 3, &s, |x, _| th.accent.mix(th.accent2, x as f32 / w as f32));
                } else {
                    b.text_right(b.w - 2, entry + 4, &s, Style::fg(th.accent).bold());
                }
            }
            Some(Err(e)) => {
                b.text_right(b.w - 2, entry + 4, &e, Style::fg(th.muted));
            }
            None => {}
        }
        if pad > 0 {
            let w = (b.w - 2) / 5;
            for (r, row) in KEYPAD.iter().enumerate() {
                for (c, k) in row.iter().enumerate() {
                    let q = Rect::new(1 + c as i32 * w, foot + r as i32 * 2, w - 1, 1);
                    let op = !k.chars().all(|c| c.is_ascii_digit() || c == '.');
                    let bg = if *k == "=" { th.accent } else if op { th.sel } else { th.surface };
                    b.fill(q, bg);
                    b.text_center(q, q.y, k, Style::fg(if *k == "=" { th.on(th.accent) } else { th.text }).bold());
                    self.keys.push((q, k));
                }
            }
        }
        let y = b.h - 1;
        b.fill(Rect::new(0, y, b.w, 1), th.surface);
        hints(b, 1, y, b.w - 2, &[("Enter", "keep and copy"), ("↑", "history"), ("ans", "last")], th);
    }
    fn cursor(&self) -> Option<Cursor> {
        self.screen
    }
    fn key(&mut self, k: KeyEvent, cx: &mut Cx) {
        match k.code {
            KeyCode::Enter => self.enter(cx),
            KeyCode::Up | KeyCode::Down => {
                let n = self.history.len();
                if n > 0 {
                    let i = match (self.pick, k.code) {
                        (None, KeyCode::Up) => Some(n - 1),
                        (Some(i), KeyCode::Up) => Some(i.saturating_sub(1)),
                        (Some(i), _) if i + 1 < n => Some(i + 1),
                        _ => None,
                    };
                    self.pick = i;
                    self.input = Input::new(i.map(|i| self.history[i].0.as_str()).unwrap_or(""));
                }
            }
            KeyCode::Esc if self.input.text.is_empty() => *cx.close = true,
            KeyCode::Esc => self.input.clear(),
            KeyCode::Char(c) if "+*/^%".contains(c) => self.press(&c.to_string(), cx),
            _ => {
                self.input.key(&k);
                self.pick = None;
            }
        }
    }
    fn mouse(&mut self, m: Mouse, cx: &mut Cx) {
        if let MouseEventKind::Down(MouseButton::Left) = m.kind
            && let Some((_, k)) = self.keys.iter().find(|(r, _)| r.contains(m.x, m.y)) {
                self.press(k, cx);
            }
    }
    fn paste(&mut self, s: &str, _cx: &mut Cx) {
        self.input.insert(s.trim());
    }

    fn saved(&self) -> Option<super::Saved> {
        Some(super::Saved::new("calculator", None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(s: &str) -> f64 {
        eval(s, &HashMap::from([("r".to_string(), 4.0)])).unwrap_or_else(|x| panic!("{s}: {x}"))
    }

    #[test]
    fn arithmetic() {
        assert_eq!(e("1+2*3"), 7.0);
        assert_eq!(e("2^3^2"), 512.0);
        assert_eq!(e("-2^2"), -4.0);
        assert_eq!(e("2**3"), 8.0);
        assert_eq!(e("(1+2)3"), 9.0);
        assert_eq!(e("2r"), 8.0);
        assert_eq!(e("7 % 4"), 3.0);
        assert_eq!(e("15% * 80"), 12.0);
        assert_eq!(e("200 + 10%"), 200.1);
        assert_eq!(e("5!"), 120.0);
        assert_eq!(e("0xff"), 255.0);
        assert_eq!(e("1.5e3"), 1500.0);
        assert_eq!(e("sqrt(16) + max(1, 5, 2)"), 9.0);
        assert_eq!(e("√9"), 3.0);
        assert!((e("sin(pi/2)") - 1.0).abs() < 1e-12);
    }

    #[test]
    fn errors_not_panics() {
        for s in ["", "1+", "1/0", "foo", "1..2", "(", ")", "sqrt()", "sqrt(-1)", "0x", "2 $ 3", &"(".repeat(5000), &"-".repeat(5000)] {
            assert!(eval(s, &HashMap::new()).is_err(), "{s:.20}");
        }
    }

    #[test]
    fn formatting() {
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1e20), "1e20");
        assert_eq!(format(-2.5), "-2.5");
        assert_eq!(format(1.0 / 3.0), "0.3333333333");
        assert_eq!(grouped("-1234567.25"), "-1,234,567.25");
        assert_eq!(grouped("123"), "123");
    }
}

//! A small, language-agnostic highlighter. It knows comments, strings, numbers,
//! keywords and calls, which covers most of what helps when reading code.

use crate::gfx::Rgb;
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Text,
    Comment,
    Str,
    Num,
    Key,
    Type,
    Call,
    Head,
    Punct,
}

#[derive(Clone, Copy)]
pub struct Lang {
    pub name: &'static str,
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    keys: &'static str,
}

const C_KEYS: &str = "auto break case char const continue default do double else enum extern float for goto if inline int long register return short signed sizeof static struct switch typedef union unsigned void volatile while class namespace template typename public private protected virtual override new delete using try catch throw nullptr true false bool constexpr include define ifdef ifndef endif pragma";
const JS_KEYS: &str = "async await break case catch class const continue debugger default delete do else enum export extends false finally for from function get if implements import in instanceof interface let new null of private protected public return set static super switch this throw true try type typeof undefined var void while yield as readonly";
const RS_KEYS: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while";
const PY_KEYS: &str = "and as assert async await break class continue def del elif else except finally for from global if import in is lambda None nonlocal not or pass raise return True False try while with yield match case self";
const SH_KEYS: &str = "if then else elif fi for in do done while until case esac function return local export readonly declare unset shift exit break continue source alias set echo cd test true false";
const GO_KEYS: &str = "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false make new len cap append string int bool error byte";
const SQL_KEYS: &str = "select from where insert into values update set delete create table drop alter index join left right inner outer on group by order having limit offset and or not null primary key references as distinct union SELECT FROM WHERE INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE DROP ALTER INDEX JOIN LEFT RIGHT INNER OUTER ON GROUP BY ORDER HAVING LIMIT OFFSET AND OR NOT NULL PRIMARY KEY REFERENCES AS DISTINCT UNION";

const fn lang(name: &'static str, line: &'static [&'static str], block: Option<(&'static str, &'static str)>, quotes: &'static str, keys: &'static str) -> Lang {
    Lang { name, line, block, quotes, keys }
}

const C_BLOCK: Option<(&str, &str)> = Some(("/*", "*/"));

pub fn detect(file: &str, first_line: &str) -> Option<Lang> {
    let base = file.rsplit('/').next().unwrap_or(file).to_lowercase();
    let ext = base.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    Some(match (base.as_str(), ext) {
        (_, "rs") => lang("Rust", &["//"], C_BLOCK, "\"", RS_KEYS),
        (_, "c" | "h" | "cc" | "cpp" | "hpp" | "cxx" | "java" | "cs" | "kt" | "swift" | "zig" | "glsl") => lang("C family", &["//"], C_BLOCK, "\"'", C_KEYS),
        (_, "js" | "ts" | "jsx" | "tsx" | "mjs" | "cjs") => lang("JavaScript", &["//"], C_BLOCK, "\"'`", JS_KEYS),
        (_, "go") => lang("Go", &["//"], C_BLOCK, "\"'`", GO_KEYS),
        (_, "py" | "pyi") => lang("Python", &["#"], Some(("\"\"\"", "\"\"\"")), "\"'", PY_KEYS),
        (_, "rb") => lang("Ruby", &["#"], None, "\"'", "def end class module if else elsif unless while do return yield begin rescue ensure require attr_accessor nil true false self then case when puts"),
        (_, "lua") => lang("Lua", &["--"], Some(("--[[", "]]")), "\"'", "and break do else elseif end false for function goto if in local nil not or repeat return then true until while"),
        (_, "sh" | "bash" | "zsh" | "fish") | (".bashrc" | ".profile" | ".zshrc" | ".bash_profile" | "pkgbuild", _) => lang("Shell", &["#"], None, "\"'", SH_KEYS),
        (_, "sql") => lang("SQL", &["--"], C_BLOCK, "'\"", SQL_KEYS),
        (_, "css" | "scss") => lang("CSS", &[], C_BLOCK, "\"'", "important media import keyframes"),
        (_, "html" | "xml" | "svg") => lang("Markup", &[], Some(("<!--", "-->")), "\"", ""),
        (_, "json" | "jsonc") => lang("JSON", &["//"], None, "\"", "true false null"),
        (_, "toml" | "ini" | "conf" | "cfg" | "service" | "desktop") => lang("Config", &["#", ";"], None, "\"'", "true false"),
        (_, "yml" | "yaml") => lang("YAML", &["#"], None, "\"'", "true false null yes no"),
        (_, "md" | "markdown") => lang("Markdown", &[], None, "`", ""),
        ("makefile" | "dockerfile" | "justfile", _) => lang("Build file", &["#"], None, "\"'", "FROM RUN COPY ADD CMD ENTRYPOINT ENV WORKDIR EXPOSE ARG USER VOLUME ifeq else endif include"),
        _ if first_line.starts_with("#!") && first_line.contains("python") => lang("Python", &["#"], Some(("\"\"\"", "\"\"\"")), "\"'", PY_KEYS),
        _ if first_line.starts_with("#!") => lang("Shell", &["#"], None, "\"'", SH_KEYS),
        _ => return None,
    })
}

/// Highlight one line. `in_block` says whether it starts inside a block comment;
/// the returned flag says whether the next one does.
pub fn line(l: &Lang, s: &[char], mut in_block: bool) -> (Vec<Tok>, bool) {
    let mut out = vec![Tok::Text; s.len()];
    let starts = |i: usize, p: &str| p.chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c));
    if l.name == "Markdown" {
        let first = s.iter().position(|c| !c.is_whitespace());
        match first.map(|i| (i, s[i])) {
            Some((_, '#')) => return (vec![Tok::Head; s.len()], false),
            Some((_, '>')) => return (vec![Tok::Comment; s.len()], false),
            Some((i, '-' | '*' | '+')) if s.get(i + 1) == Some(&' ') => out[i] = Tok::Key,
            _ => {}
        }
    }
    if l.name == "Config" && s.first() == Some(&'[') {
        return (vec![Tok::Head; s.len()], false);
    }
    let mut i = 0;
    while i < s.len() {
        if let Some((open, close)) = l.block
            && (in_block || starts(i, open)) {
                let mut j = if in_block { i } else { i + open.len() };
                in_block = true;
                while j < s.len() && !starts(j, close) {
                    j += 1;
                }
                if j < s.len() {
                    j += close.len();
                    in_block = false;
                }
                let j = j.min(s.len());
                out[i..j].fill(if l.name == "Python" { Tok::Str } else { Tok::Comment });
                i = j;
                continue;
            }
        let c = s[i];
        let hash_ok = |p: &&str| **p != *"#" || i == 0 || s[i - 1].is_whitespace();
        if l.line.iter().any(|p| starts(i, p) && hash_ok(p)) {
            out[i..].fill(Tok::Comment);
            break;
        }
        if l.quotes.contains(c) {
            let mut j = i + 1;
            while j < s.len() && s[j] != c {
                j += if s[j] == '\\' { 2 } else { 1 };
            }
            let j = (j + 1).min(s.len());
            out[i..j].fill(Tok::Str);
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < s.len() && (s[j].is_ascii_alphanumeric() || s[j] == '_' || (s[j] == '.' && s.get(j + 1).is_some_and(|c| c.is_ascii_digit()))) {
                j += 1;
            }
            out[i..j].fill(Tok::Num);
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let mut j = i;
            while j < s.len() && (s[j].is_alphanumeric() || s[j] == '_') {
                j += 1;
            }
            let word: String = s[i..j].iter().collect();
            let t = if l.keys.split(' ').any(|k| k == word) {
                Tok::Key
            } else if s.get(j) == Some(&'(')
                || (l.name == "Rust" && s.get(j) == Some(&'!'))
                || (matches!(l.name, "Config" | "YAML") && s[..i].iter().all(|c| c.is_whitespace() || *c == '-'))
            {
                Tok::Call
            } else if c.is_uppercase() && !matches!(l.name, "Markdown" | "Markup" | "Shell") {
                Tok::Type
            } else {
                Tok::Text
            };
            out[i..j].fill(t);
            i = j;
            continue;
        }
        if "{}[]();,<>=+-*/&|!:.".contains(c) && l.name != "Markdown" {
            out[i] = Tok::Punct;
        }
        i += 1;
    }
    (out, in_block)
}

pub fn color(t: Tok, th: &Theme) -> Rgb {
    match t {
        Tok::Text => th.text,
        Tok::Comment => th.muted,
        Tok::Str => th.good,
        Tok::Num => th.warn,
        Tok::Key => th.accent2,
        Tok::Type => th.ansi[6],
        Tok::Call => th.ansi[4],
        Tok::Head => th.accent,
        Tok::Punct => th.text.mix(th.muted, 0.6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(file: &str, s: &str, b: bool) -> (Vec<Tok>, bool) {
        line(&detect(file, "").unwrap(), &s.chars().collect::<Vec<_>>(), b)
    }

    #[test]
    fn rust_basics() {
        let (t, b) = toks("a.rs", "let x = \"//\"; // hi", false);
        assert_eq!((t[0], t[8], t[9], t[15], b), (Tok::Key, Tok::Str, Tok::Str, Tok::Comment, false));
    }

    #[test]
    fn block_comments_carry_over() {
        let (_, b) = toks("a.c", "int a; /* start", false);
        assert!(b);
        let (t, b) = toks("a.c", "end */ int", true);
        assert_eq!((t[0], t[7], b), (Tok::Comment, Tok::Key, false));
    }

    #[test]
    fn unterminated_string_is_safe() {
        toks("a.py", "x = 'abc\\", false);
        toks("a.sh", "echo $#", false);
    }
}

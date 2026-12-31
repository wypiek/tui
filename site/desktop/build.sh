#!/usr/bin/env bash
# Build the desktop for the site: ../tui.wasm, from the same source as the real thing.
set -eu
cd "$(dirname "$0")"
rm -rf gen && cp -r ../../src gen
rm -r gen/main.rs gen/ipc.rs gen/dbus.rs gen/conmouse.rs gen/tape.rs gen/fonts
python3 - <<'PY'
import re, pathlib
real = pathlib.Path('../../src/sys.rs').read_text()
types = real[real.index('#[derive(Clone, Debug, Default)]\npub struct Proc'):real.index('#[derive(Clone)]\npub struct Sys')]
human = real[real.index('pub fn human('):real.index('#[cfg(test)]')]
pathlib.Path('gen/sys.rs').write_text(pathlib.Path('web/sys.rs').read_text().replace('@TYPES@', types).replace('@HUMAN@', human))
for a, b in (('render.rs', 'render.rs'), ('auth.rs', 'auth.rs'), ('web.rs', 'web.rs'), ('lib.rs', 'lib.rs'), ('update.rs', 'update.rs'), ('runner.rs', 'runner.rs'), ('music.rs', 'music.rs'), ('steam.rs', 'steam.rs'), ('keep.rs', 'keep.rs'), ('picture.rs', 'picture.rs'), ('terminal.rs', 'apps/terminal.rs')):
    pathlib.Path('gen', b).write_text(pathlib.Path('web', a).read_text())

def edit(name, *pairs):
    f = pathlib.Path('gen', name); s = f.read_text()
    for a, b in pairs:
        assert a in s, f'{name}: `{a}` is gone; update build.sh'
        s = s.replace(a, b)
    f.write_text(s)

version = re.search(r'^version = "(.*)"', pathlib.Path('../../Cargo.toml').read_text(), re.M)[1]
edit('update.rs', ('@VERSION@', version))
# Nothing outlives the page, so there is nothing to remember.
edit('session.rs', ('use std::os::fd::AsRawFd;\n', ''), ('    let d = crate::config::state_dir();\n    std::fs::create_dir_all(&d).ok()?;', '    None\n}\n#[cfg(any())]\npub fn claim() -> Option<Claim> {'))
# Threads and Unix calls the browser has no equivalent for.
for f in ('shell/mod.rs', 'shell/input.rs', 'shell/extras.rs', 'apps/files.rs', 'apps/viewer.rs', 'apps/games.rs'):
    edit(f, ('std::thread::spawn(', 'crate::web::spawn('))
s = pathlib.Path('gen/shell/mod.rs').read_text()
i = s.index('    fn exec(&mut self, c: &str, game: Option<String>) {'); j = s.index('    fn ask(&mut self')
s = s[:i] + '    fn exec(&mut self, _: &str, _: Option<String>) {\n        self.notify("Nothing to start here", "Other programs need the real thing", false);\n    }\n\n' + s[j:]
pathlib.Path('gen/shell/mod.rs').write_text(s)
edit('shell/mod.rs', ('std::thread::sleep(', 'crate::web::sleep('), ('"../../config.example.toml"', '"../../../../config.example.toml"'), ('d.rend.console && !crate::keep::kept() && crate::conmouse::start(tx.clone())', 'false'),
     ('    sys: Sys,\n    tx: Sender<Msg>,', '    pub sys: Sys,\n    pub tx: Sender<Msg>,'), ('    rend: Renderer,\n    screen', '    pub rend: Renderer,\n    screen'), ('    quit: bool,\n    restart', '    pub quit: bool,\n    restart'))
edit('apps/files.rs', ('use std::os::unix::fs::{MetadataExt, PermissionsExt};', 'use crate::web::{MetaExt, PermExt};'), ('std::os::unix::fs::symlink(fs::read', 'crate::web::symlink(fs::read'), ('let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));', ''), ('use std::os::unix::ffi::OsStrExt;', 'use crate::web::OsStrExt;'))
PY
cargo build --release --target wasm32-wasip1 "$@"
cp "${CARGO_TARGET_DIR:-target}"/wasm32-wasip1/release/tui_web.wasm ../tui.wasm
if command -v wasm-opt >/dev/null; then wasm-opt -O3 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue ../tui.wasm -o ../tui.wasm; fi
ls -l ../tui.wasm

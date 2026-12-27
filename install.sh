#!/bin/sh
# Install TUI.
#
#   ./install.sh            for you, into ~/.local/bin
#   ./install.sh --system   for everyone, plus an entry on the login screen (uses sudo)
#   ./install.sh --remove   undo either; your settings are kept
set -eu
cd "$(dirname "$0")"

user_bin="$HOME/.local/bin"
say() { printf '%s\n' "$*"; }
root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }

# A release comes with the program ready to run; the source has to be built.
build() {
    prog=tui
    [ ! -f tui ] || return 0
    prog=target/release/tui
    if ! command -v cargo >/dev/null; then
        say "Rust is needed to build TUI. Get it from https://rustup.rs and run this again."
        exit 1
    fi
    cargo build --release --locked
}

# Put the program in place in one step, so it can be replaced while it runs.
place() {
    $1 install -Dm755 "$prog" "$2.new"
    $1 mv -f "$2.new" "$2"
}

case "${1:-}" in
    "")
        build
        [ -e "$user_bin/tui" ] && had=yes || had=
        place "" "$user_bin/tui"
        say "Installed $user_bin/tui"
        [ -n "$had" ] || case ":$PATH:" in
            *":$user_bin:"*) say "Start it with: tui" ;;
            *) say "Add $user_bin to your PATH, then start it with: tui" ;;
        esac
        ;;
    --system)
        build
        place root /usr/local/bin/tui
        root install -Dm755 data/tui-session /usr/local/bin/tui-session
        root install -Dm644 data/tui.desktop /usr/share/wayland-sessions/tui.desktop
        [ -e /etc/pam.d/tui ] || root install -Dm644 data/pam /etc/pam.d/tui
        say "Installed. Pick TUI on your login screen, or run: tui"
        command -v cage >/dev/null || say "The login screen entry also needs 'cage' and a terminal such as 'foot'."
        ;;
    --remove)
        rm -f "$user_bin/tui"
        for f in /usr/local/bin/tui /usr/local/bin/tui-session /usr/share/wayland-sessions/tui.desktop /etc/pam.d/tui; do
            [ ! -e "$f" ] || root rm -f "$f"
        done
        say "Removed. Settings remain in ~/.config/tui."
        ;;
    *)
        sed -n '2,7s/^# \{0,1\}//p' "$0"
        exit 2
        ;;
esac

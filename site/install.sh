#!/bin/sh
# Install TUI, a Linux desktop made of text. https://github.com/wypiek/tui
#
#   curl -fsSL <this file> | sh                    for you, into ~/.local/bin
#   curl -fsSL <this file> | sh -s -- --system     for everyone, and on the login screen (uses sudo)
#   curl -fsSL <this file> | sh -s -- --remove     undo either; your settings are kept
#
# It downloads the source, builds it with Rust, and runs the installer that comes with
# it. The source stays in ~/.local/share/tui/source, so running this again updates TUI.
set -eu

repo="${TUI_REPO:-https://github.com/wypiek/tui}"
src="${XDG_DATA_HOME:-$HOME/.local/share}/tui/source"

say() { printf '%s\n' "$*"; }
stop() { say "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

# Everything is in a function, so half a download does nothing.
main() {
    case "${1:-}" in
        "" | --system | --remove) ;;
        *) stop "Unknown option: $1. Use --system, --remove or nothing." ;;
    esac
    [ "$(uname -s)" = Linux ] || stop "TUI runs on Linux only."
    have git || stop "git is needed. Install it with your package manager and run this again."

    # rustup puts cargo here, which a new shell may not know about yet.
    if ! have cargo && [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH="$HOME/.cargo/bin:$PATH"
    fi
    if [ "${1:-}" != --remove ]; then
        have cargo || stop "Rust is needed to build TUI. Get it from https://rustup.rs and run this again."
        have cc || stop "A C linker is needed: install gcc (or build-essential) and run this again."
    fi

    if [ -d "$src/.git" ]; then
        say "Updating the source in $src"
        git -C "$src" fetch --quiet --depth 1 origin HEAD
        git -C "$src" reset --quiet --hard FETCH_HEAD
    else
        [ ! -e "$src" ] || stop "$src is in the way. Move it and run this again."
        say "Downloading the source to $src"
        mkdir -p "$(dirname "$src")"
        git clone --quiet --depth 1 "$repo" "$src"
    fi

    [ "${1:-}" = --remove ] || say "Building. This takes a minute or two."
    "$src/install.sh" "$@"

    if [ "${1:-}" = --remove ]; then
        rm -rf "$src"
        rmdir "$(dirname "$src")" 2>/dev/null || :
    fi
}

main "$@"

#!/bin/sh
# Install or update TUI, a Linux desktop made of text. https://github.com/wypiek/tui
#
#   curl -fsSL <this file> | sh                    for you, into ~/.local/bin
#   curl -fsSL <this file> | sh -s -- --system     for everyone, and on the login screen (uses sudo)
#   curl -fsSL <this file> | sh -s -- --source     build it here instead of downloading it built
#   curl -fsSL <this file> | sh -s -- --remove     undo it; your settings are kept
#
# It downloads the newest release, checks it, and runs the installer that comes with it.
# Where no release fits, it builds TUI from source with Rust, in ~/.local/share/tui/source.
# Running it again updates TUI. So does "tui update", which runs this same script.
set -eu

repo="${TUI_REPO:-https://github.com/wypiek/tui}"
src="${XDG_DATA_HOME:-$HOME/.local/share}/tui/source"

say() { printf '%s\n' "$*"; }
stop() { say "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
fetch() { if have curl; then curl -fsSL -o "$2" "$1"; else wget -qO "$2" "$1"; fi; }

# Download the release into $tmp. Fails, saying why, when there is none that works here.
release() {
    case "$(uname -m)" in
        x86_64 | amd64) name=tui-x86_64 ;;
        aarch64 | arm64) name=tui-aarch64 ;;
        *) say "There is no ready-made TUI for $(uname -m)."; return 1 ;;
    esac
    have curl || have wget || { say "Without curl or wget, the ready-made TUI cannot be downloaded."; return 1; }
    say "Downloading TUI"
    for f in "$name.tar.gz" "$name.tar.gz.sha256"; do
        fetch "$repo/releases/latest/download/$f" "$tmp/$f" 2>/dev/null || { say "The ready-made TUI could not be downloaded."; return 1; }
    done
    # A bad download is worth stopping for, not working around.
    (cd "$tmp" && sha256sum -c "$name.tar.gz.sha256" >/dev/null 2>&1) || stop "The download is damaged. Run this again."
    tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
    "$tmp/$name/tui" --version >/dev/null 2>&1 || { say "The ready-made TUI does not run on this system."; return 1; }
    from="$tmp/$name"
}

source_code() {
    have git || stop "git is needed. Install it with your package manager and run this again."
    # rustup puts cargo here, which a new shell may not know about yet.
    if ! have cargo && [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH="$HOME/.cargo/bin:$PATH"
    fi
    if [ "$1" != --remove ]; then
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
    [ "$1" = --remove ] || say "Building. This takes a minute or two."
    from="$src"
}

# Everything is in functions, so half a download does nothing.
main() {
    how= build=
    for a in "$@"; do
        case "$a" in
            --system | --remove) how="$a" ;;
            --source) build=yes ;;
            *) stop "Unknown option: $a. Use --system, --source, --remove or nothing." ;;
        esac
    done
    [ "$(uname -s)" = Linux ] || stop "TUI runs on Linux only."

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' HUP INT TERM
    if [ "$how" = --remove ] && [ -f "$src/install.sh" ]; then
        from="$src"
    elif [ -n "$build" ] || ! release; then
        [ -n "$build" ] || say "Building it from source instead."
        source_code "$how"
    fi
    "$from/install.sh" ${how:+"$how"}

    if [ "$how" = --remove ]; then
        rm -rf "$src"
        rmdir "$(dirname "$src")" 2>/dev/null || :
    elif [ "$from" != "$src" ] && [ -d "$src/.git" ]; then
        say "The source in $src is no longer needed; you can delete it."
    fi
}

main "$@"

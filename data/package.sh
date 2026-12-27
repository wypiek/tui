#!/bin/sh
# Build TUI and pack it for a release: dist/tui-ARCH.tar.gz and its checksum.
set -eu
cd "$(dirname "$0")/.."
name="tui-$1"
cargo build --release --locked
rm -rf "dist/$name"
mkdir -p "dist/$name"
cp target/release/tui install.sh LICENSE "dist/$name/"
cp -r data "dist/$name/data"
rm -f "dist/$name/data/package.sh" "dist/$name/data/notes.sh"
tar -C dist --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
rm -rf "dist/$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")

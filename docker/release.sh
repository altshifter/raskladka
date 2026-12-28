#!/bin/sh
# Builds the release archives into dist/release. In the development container:
#   sh docker/dev.sh sh docker/release.sh
set -e
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
target=${CARGO_TARGET_DIR:-target}
out=dist/release
win=raskladka-$version-windows-x64
lin=raskladka-$version-linux-x64

cargo build --locked --release -p raskladka --target x86_64-pc-windows-gnu
cargo build --locked --release -p raskladka --target x86_64-unknown-linux-gnu

rm -rf "$out"
mkdir -p "$out/$win" "$out/$lin"
cp "$target"/x86_64-pc-windows-gnu/release/raskladka.exe "$target"/x86_64-pc-windows-gnu/release/raskladka-tray.exe "$out/$win/"
cp "$target"/x86_64-unknown-linux-gnu/release/raskladka "$out/$lin/"
for d in "$win" "$lin"; do
  cp LICENSE-MIT LICENSE-APACHE CHANGELOG.md "$out/$d/"
  cp data/README.md "$out/$d/LICENSE-MODEL.md"
  cp docs/package.txt "$out/$d/README.txt"
done
sed -i 's/$/\r/' "$out/$win/README.txt"
cd "$out"
zip -qr "$win.zip" "$win"
tar --owner=0 --group=0 -czf "$lin.tar.gz" "$lin"
sha256sum "$win.zip" "$lin.tar.gz" > SHA256SUMS
cat SHA256SUMS

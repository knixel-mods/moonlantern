#!/bin/sh
# Build a release download: dist/moonlantern-<version>-linux-x86_64.tar.gz
# Run from the app folder:  sh packaging/make-release.sh
set -eu

cd "$(dirname "$0")/.."
cargo=${CARGO:-$HOME/.cargo/bin/cargo}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="moonlantern-$version-linux-x86_64"

# Stop if any library has a known security problem (needs: cargo install cargo-audit --locked).
if "$cargo" audit --version >/dev/null 2>&1; then
    "$cargo" audit
else
    echo "Note: cargo-audit isn't installed, so libraries weren't scanned for known security problems."
fi

"$cargo" build --release
python3 -I packaging/gen-third-party.py

rm -rf "dist/$name"
mkdir -p "dist/$name/icons"
cp target/release/moonlantern LICENSE THIRD-PARTY-LICENSES.txt README.md "dist/$name/"
cp packaging/moonlantern.desktop packaging/install.sh packaging/uninstall.sh "dist/$name/"
cp packaging/icons/* "dist/$name/icons/"
chmod +x "dist/$name/install.sh" "dist/$name/uninstall.sh" "dist/$name/moonlantern"
tar -C dist -czf "dist/$name.tar.gz" "$name"
# The app's updater only installs a download that matches this fingerprint: upload both files.
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "dist/$name.tar.gz"
echo "dist/$name.tar.gz.sha256"

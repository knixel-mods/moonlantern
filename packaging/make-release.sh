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

# Build inside an older distro (packaging/Containerfile, needs podman) so the program
# also runs on systems with an older glibc than this PC, such as older Bazzite or SteamOS.
max_glibc=2.35
rust_version=$("${cargo%/cargo}/rustc" --version | cut -d' ' -f2)
podman build -q -t "moonlantern-build:$rust_version" --build-arg "RUST_VERSION=$rust_version" packaging >/dev/null
podman run --rm -v "$PWD:/src:Z" -v moonlantern-cargo-registry:/usr/local/cargo/registry -w /src \
    -e CARGO_TARGET_DIR=/src/target/release-compat "moonlantern-build:$rust_version" \
    cargo build --release --locked
binary=target/release-compat/release/moonlantern

needed=$(objdump -T "$binary" | grep -o 'GLIBC_[0-9.]*' | cut -d_ -f2 | sort -uV | tail -1)
if [ "$(printf '%s\n%s\n' "$needed" "$max_glibc" | sort -V | tail -1)" != "$max_glibc" ]; then
    echo "Stopped: the program needs glibc $needed, newer than $max_glibc." >&2
    exit 1
fi
echo "Program needs glibc $needed or newer (limit: $max_glibc)."

python3 -I packaging/gen-third-party.py

rm -rf "dist/$name"
mkdir -p "dist/$name/icons"
cp "$binary" LICENSE THIRD-PARTY-LICENSES.txt README.md "dist/$name/"
cp packaging/moonlantern.desktop packaging/install.sh packaging/uninstall.sh "dist/$name/"
cp packaging/icons/* "dist/$name/icons/"
chmod +x "dist/$name/install.sh" "dist/$name/uninstall.sh" "dist/$name/moonlantern"
tar -C dist -czf "dist/$name.tar.gz" "$name"
# The app's updater only installs a download that matches this fingerprint: upload both files.
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "dist/$name.tar.gz"
echo "dist/$name.tar.gz.sha256"

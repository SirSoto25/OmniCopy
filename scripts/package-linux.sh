#!/usr/bin/env bash
# Builds the Linux release tarball: GUI binary, CLI, desktop entry and icon.
set -euo pipefail
version="${1:-$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')}"
target="${2:-x86_64-unknown-linux-gnu}"
root="target/dist/omnicopy-${version}-${target}"
mkdir -p "${root}/bin" "${root}/share/applications" "${root}/share/icons/hicolor/scalable/apps"

cargo build --release -p omnicopy-gui -p omnicopy-cli --target "${target}"
cp "target/${target}/release/omnicopy-gui" "${root}/bin/"
cp "target/${target}/release/omnicopy" "${root}/bin/"
cp "crates/omnicopy-gui/res/omnicopy.desktop" "${root}/share/applications/"
cp "crates/omnicopy-gui/res/omnicopy.svg" "${root}/share/icons/hicolor/scalable/apps/"
cp README.md LICENSE-MIT LICENSE-APACHE "${root}/"

tar -C target/dist -czf "target/dist/omnicopy-${version}-${target}.tar.gz" "omnicopy-${version}-${target}"
echo "target/dist/omnicopy-${version}-${target}.tar.gz"

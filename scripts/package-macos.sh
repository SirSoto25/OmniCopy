#!/usr/bin/env bash
# Builds the macOS release tarball. By default builds a universal (arm64 + x86_64) binary.
set -euo pipefail
version="${1:-$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')}"
target="${2:-universal-apple-darwin}"
root="target/dist/omnicopy-${version}-${target}"
mkdir -p "${root}/bin"

if [ "${target}" = "universal-apple-darwin" ]; then
  targets=("aarch64-apple-darwin" "x86_64-apple-darwin")
else
  targets=("${target}")
fi

for t in "${targets[@]}"; do
  cargo build --release -p omnicopy-gui -p omnicopy-cli --target "${t}"
done

if [ "${#targets[@]}" -gt 1 ]; then
  lipo -create \
    target/${targets[0]}/release/omnicopy-gui \
    target/${targets[1]}/release/omnicopy-gui \
    -output "${root}/bin/omnicopy-gui"
  lipo -create \
    target/${targets[0]}/release/omnicopy \
    target/${targets[1]}/release/omnicopy \
    -output "${root}/bin/omnicopy"
else
  cp "target/${targets[0]}/release/omnicopy-gui" "${root}/bin/"
  cp "target/${targets[0]}/release/omnicopy" "${root}/bin/"
fi
chmod +x "${root}/bin/omnicopy-gui" "${root}/bin/omnicopy"
cp README.md LICENSE-MIT LICENSE-APACHE "${root}/"

archive="target/dist/omnicopy-${version}-${target}.tar.gz"
tar -C target/dist -czf "${archive}" "omnicopy-${version}-${target}"
shasum -a 256 "${archive}" > "${archive}.sha256"
echo "${archive}"

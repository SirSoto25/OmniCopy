# Release process

1. Bump the workspace version in `Cargo.toml`.
2. Update `CHANGELOG.md` with the new section.
3. Confirm `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
   and `cargo test --workspace` pass, and CI is green on Linux and Windows.
4. Build the artifacts locally with `scripts/package-linux.sh <version>` and
   confirm no `replica/` files or reference screenshots are inside.
5. Tag and push:
   ```bash
   git tag -a v<version> -m "OmniCopy v<version>"
   git push origin v<version>
   ```
6. Publish the release with `gh release create v<version> --notes-file docs/release-notes-v<version>.md`
   after uploading the archives, and paste the SHA-256 of each artifact.
7. After the manual checklists pass on the released binaries, update
   `replica/features.csv` and note the release link.
8. Open M7 tracking issues for the deferred items.

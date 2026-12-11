# OmniCopy M6 — Packaging and the first public release Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship v0.1.0 as a public release: release automation, a desktop entry and app icon, install notes, a curated README and changelog, a version-checked About box, and a tagged GitHub Release with Linux and Windows artifacts.

**Architecture:** A `cargo dist` workflow builds per-target archives and installers on tags and on PRs (via a release branch for manual promotion). The GUI gets a version string, an About panel with a license notice, and embedded build metadata; packaging adds a Linux `.desktop` file and a Windows app icon resource. Docs cover installing from a release, the manual test status, and known limits.

**Tech Stack:** Rust 2024, cargo-dist 0.3x, `cargo-about` metadata in `Cargo.toml`, `embed-resource` on Windows, GitHub Releases.

**Spec:** `docs/superpowers/specs/2026-12-10-omnicopy-design.md` (M6 row), `replica/features.csv` (packaging rows).

## Global Constraints

- Every shipped binary is built from `main` tagged `v0.1.0`; no local artifacts in the repo.
- The GUI shows the version and a "not affiliated with TeraCopy or Code Sector" notice in About.
- Linux artifact: `omnicopy` binary in a `.tar.gz` plus a `.desktop` entry; Windows artifact: `.zip` with `omnicopy.exe` and `omnicopy-gui.exe` (or a single GUI binary) and an icon.
- No TeraCopy assets anywhere in the artifacts.
- The release notes list the manual-check status honestly: automated tests green, manual checklists on `docs/manual-test-m*.md` pending or passed.
- `features.csv` `clone=yes` only for rows with an automated test and a passed manual check; the release notes link to the matrix.

## Review Focus

1. A release built from the tag contains exactly what the notes say and nothing from the reference screenshots.
2. The About box cannot claim a version different from `CARGO_PKG_VERSION` at runtime.
3. The desktop entry launches the GUI with a valid icon on a clean Linux user account.
4. Windows users can run the GUI without an installer and without admin rights.
5. The README's claims match the features that actually shipped (no dead roadmap items).
6. CI stays green with the new packaging jobs and does not publish from pull requests.

---

### Task 1: Release metadata and packaging configuration

**Files:**
- Modify: `Cargo.toml` (workspace metadata, dist profile)
- Create: `dist-workspace.toml`
- Create: `.github/workflows/dist.yml`
- Create: `crates/omnicopy-gui/res/omnicopy.desktop`
- Create: `crates/omnicopy-gui/res/omnicopy.svg` (original, simple, no TeraCopy shape)
- Create: `crates/omnicopy-gui/build.rs` + `crates/omnicopy-gui/res/app.rc` (Windows icon)
- Create: `crates/omnicopy-gui/res/omnicopy.ico` (generated from the SVG, original art)
- Test: none (config), CI is the check

**Interfaces:**
- Consumes: workspace crates.
- Produces: `dist-workspace.toml` targets `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`; archives include `README.md`, `LICENSE-MIT`, `LICENSE-APACHE`, `docs/manual-test-*.md`; `omnicopy.desktop` installed under `share/applications` in the tar and the `.deb` if generated.

- [ ] **Step 1: Configure cargo-dist**

`Cargo.toml` `[workspace.metadata.dist]`:

```toml
[workspace.metadata.dist]
cargo-dist-version = "0.30.0"
ci = "github"
installers = ["shell", "powershell"]
targets = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
dist = true
precise-builds = true
```

`cargo dist init` may rewrite this block; accept the generated values and keep the target list.

- [ ] **Step 2: Add the Linux desktop entry and icon**

`omnicopy.desktop`:
```
[Desktop Entry]
Name=OmniCopy
Comment=Fast, verifiable file copy
Exec=omnicopy-gui
Icon=omnicopy
Terminal=false
Type=Application
Categories=Utility;FileTools;
```

Add a `[package.metadata.dist]`-adjacent assets table so the tar includes the desktop file and icon (follow the cargo-dist docs for extra artifacts), or commit a `scripts/package-linux.sh` that the workflow runs as a post-build step to build `omnicopy-<ver>-x86_64.tar.gz` containing `omnicopy-gui`, `omnicopy`, the `.desktop` file and the icon.

- [ ] **Step 3: Windows icon via embed-resource**

`crates/omnicopy-gui/build.rs` compiles `res/app.rc` on `cfg(windows)` with `embed-resource`; the `.rc` references `omnicopy.ico`.

- [ ] **Step 4: Verify locally**

Run: `cargo build --workspace --release` and `cargo run -p omnicopy-cli -- --version`; confirm `0.1.0`.
Run the packaging script; list the archive contents and confirm no `replica/`, no screenshots, no TeraCopy asset.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml dist-workspace.toml .github/workflows/dist.yml crates/omnicopy-gui/res crates/omnicopy-gui/build.rs scripts/package-linux.sh
git commit -m "build: add release packaging configuration"
```

---

### Task 2: About box and build metadata

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Create: `crates/omnicopy-gui/src/views/about.rs`
- Test: `crates/omnicopy-gui/tests/about.rs`

**Interfaces:**
- Consumes: `env!("CARGO_PKG_VERSION")`.
- Produces: `about_lines() -> Vec<(&'static str, String)>` with `Version`, `License`, `Project`, `Notice`; a tab or a modal button in the toolbar that toggles the About panel.

- [ ] **Step 1: Write the failing test**

```rust
// crates/omnicopy-gui/tests/about.rs
use omnicopy_gui::views::about::about_lines;

#[test]
fn about_reports_the_crate_version_and_the_notice() {
    let lines = about_lines();
    assert!(lines.iter().any(|(label, value)| *label == "Version" && value == env!("CARGO_PKG_VERSION")));
    assert!(lines.iter().any(|(label, value)| *label == "Notice" && value.contains("not affiliated")));
    assert!(lines.iter().any(|(label, _)| *label == "License"));
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p omnicopy-gui --test about`
Expected: FAIL.

- [ ] **Step 3: Implement**

`about_lines` returns static, non-user-controlled values. The toolbar gets an "About" button with a `Tab::About` panel (extend the `Tab` enum); the panel renders the lines and a close button.

- [ ] **Step 4: Run the tests and the gate**

Run: `cargo test -p omnicopy-gui && cargo clippy --workspace --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omnicopy-gui/src/views/about.rs crates/omnicopy-gui/src/views/mod.rs crates/omnicopy-gui/src/app.rs crates/omnicopy-gui/tests/about.rs
git commit -m "feat: add the about panel"
```

---

### Task 3: Public README, changelog and release notes

**Files:**
- Modify: `README.md`
- Create: `CHANGELOG.md`
- Create: `docs/release-notes-v0.1.0.md`
- Create: `docs/install.md`

- [ ] **Step 1: Rewrite the README for users**

Sections: what it is (one paragraph), install (Linux tarball, Windows zip, build from source), quick start with screenshots of the real app (capture from the running binary, never the reference screenshots), feature summary grouped by area, CLI reference table, verification model (part+rename, hashes, per-target state), roadmap status, manual test status, contributing, license.

- [ ] **Step 2: Add the changelog and release notes**

`CHANGELOG.md` starts at `## [0.1.0] - 2026-12-11` listing M1–M5 features by area and the deferred minors by reference.
`docs/release-notes-v0.1.0.md` is the GitHub release body: highlights, install, verification, known limits (manual checklists, device-loss auto-pause, Explorer shell extension, LocalSend out of scope), checksums for the artifacts.

- [ ] **Step 3: Install guide**

`docs/install.md`: Linux (extract, run, desktop entry), Windows (extract, SmartScreen note, no admin), portable mode note, CLI installation on `PATH`.

- [ ] **Step 4: Commit**

```bash
git add README.md CHANGELOG.md docs/release-notes-v0.1.0.md docs/install.md
git commit -m "docs: write the v0.1 release documentation"
```

---

### Task 4: Release workflow verification and dry run

**Files:**
- Modify: `.github/workflows/dist.yml` if the generated file needs the GUI dependencies step
- Create: `docs/release-process.md`

- [ ] **Step 1: Add the Linux GUI system dependencies to the dist workflow**

The dist build needs `libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev`; add the same apt step as `ci.yml`.

- [ ] **Step 2: Dry run on a branch**

Push a `release-dry-run` branch with `v0.1.0-rc.1` tag; confirm the artifacts exist and the Notes draft is correct. Delete the tag and branch afterwards.

- [ ] **Step 3: Document the release process**

`docs/release-process.md`: bump versions, update CHANGELOG, tag `vX.Y.Z`, wait for dist, review artifacts (no screenshots/reference files), publish, then update `features.csv` after the manual checks.

- [ ] **Step 4: Commit**

```bash
git add .github/workflows/dist.yml docs/release-process.md
git commit -m "ci: build release artifacts with gui dependencies"
```

---

### Task 5: Tag and publish v0.1.0

**Files:** none in the repo (tag + GitHub release).

- [ ] **Step 1: Confirm the gate**

Run: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`; CI green on Linux and Windows for `main`.

- [ ] **Step 2: Tag and publish**

```bash
git tag -a v0.1.0 -m "OmniCopy v0.1.0"
git push origin v0.1.0
gh release create v0.1.0 --title "OmniCopy v0.1.0" --notes-file docs/release-notes-v0.1.0.md
```

- [ ] **Step 3: Verify the published release**

`gh release view v0.1.0`; download the Linux archive and run `omnicopy-gui --version`/the GUI; confirm checksums; confirm the release notes link to the manual checklists.

- [ ] **Step 4: Post-release**

Update `features.csv` notes with the release link; open M7 tracking issues (Explorer shell, VSS/ADS/ACL, tray, localization, ignore lists, clone/rescan).

---

## Self-review notes

- Spec coverage: packaging (Task 1), about/version (Task 2), public docs (Task 3), release automation (Task 4), publish (Task 5).
- Review Focus tests: About version/notice (Task 2), artifact contents and manual check truthfulness (Tasks 1/4), CI publishing rules (Task 4).
- Packaging configuration is verified by CI and the dry-run, not by unit tests.
- The manual checklists remain the gate for flipping `features.csv` to `yes`.

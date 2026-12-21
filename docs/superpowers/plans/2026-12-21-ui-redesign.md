# Slate Studio / Tokyo Night UI Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the default iced dark look with a modern, simple Slate Studio layout using Tokyo Night dark and adapted Tokyo Night Day light themes, plus a reorganised toolbar/sidebar/content layout.

**Architecture:** Add a persisted `UiTheme` preference to `omnicopy-core`, centralise all colour tokens and widget style factories in `crates/omnicopy-gui/src/theme.rs`, resolve the effective light/dark mode in `AppState`, and rebuild the view layer with shared card/button/text helpers while keeping all existing engine behaviour and dev hooks unchanged.

**Tech Stack:** Rust, iced 0.14 widgets/themes, serde, existing workspace tests.

**Spec:** `docs/superpowers/specs/2026-12-21-ui-redesign-design.md`

## Global Constraints

- Keep iced 0.14 and existing dependencies; no new crates.
- Dark palette = Tokyo Night tokens, light palette = adapted Tokyo Night Day tokens exactly as listed in the spec.
- All existing actions and tabs stay reachable; keep `OMNICOPY_SOURCE_DIR`, `OMNICOPY_START_TAB`, `OMNICOPY_FAKE_ROWS`.
- Engine/CLI behaviour unchanged; only `Preferences` gains optional `ui_theme` with serde default.
- No external icon font; simple text glyphs/labels only.

## Review Focus

- System theme resolution when the OS reports `Mode::None` or changes mode while the app runs.
- Persisted explicit light/dark override surviving restart and preference save.
- Very narrow windows or long paths/hashes not breaking the new header/sidebar layout.
- Disabled buttons and status colours staying legible in both modes.
- File-list resize/auto-scroll/selection still working inside the new card containers.

---

### Task 1: `UiTheme` preference in core

**Files:**
- Modify: `crates/omnicopy-core/src/model.rs`
- Test: `crates/omnicopy-core/tests/store_m2.rs`, `crates/omnicopy-core/tests/task_admin.rs`, `crates/omnicopy-gui/tests/preferences_ui.rs`

**Interfaces:**
- Produces: `pub enum UiTheme { System, Light, Dark }` (Clone, Copy, Debug, Default=System, PartialEq, Eq, Serialize, Deserialize with `snake_case`), `Preferences.ui_theme: UiTheme` with `#[serde(default)]`.

- [ ] **Step 1: Write failing tests** asserting default is `UiTheme::System` and JSON missing `ui_theme` deserializes to System, and explicit Light/Dark round-trips. Add `ui_theme: UiTheme::System` to existing `Preferences` literals in tests.
- [ ] **Step 2: Run `cargo test -p omnicopy-core` and confirm failure** (missing enum/field).
- [ ] **Step 3: Add enum + field + default** in `model.rs`.
- [ ] **Step 4: Run `cargo test --workspace`; update all `Preferences { .. }` literals; confirm pass.**
- [ ] **Step 5: Commit** `feat(core): add ui_theme preference`.

### Task 2: Theme tokens and widget styles

**Files:**
- Modify: `crates/omnicopy-gui/src/theme.rs`
- Test: unit tests in `theme.rs`

**Interfaces:**
- Produces:
  - `pub enum Mode { Light, Dark }`
  - `pub struct Palette { bg, surface, surface_alt, border, text, muted, accent, accent_hover, success, warning, danger, info, selection }`
  - `pub fn palette(mode: Mode) -> Palette`
  - `pub fn iced_theme(mode: Mode) -> iced::Theme`
  - `pub fn resolve_mode(pref: UiTheme, system_dark: bool) -> Mode`
  - style helpers: `button_primary/secondary/ghost/danger/tab(palette, active)`, `card(palette)`, `card_alt(palette)`, `pill(palette)`, `progress(palette)`, `checkbox(palette)`, `scrollable(palette)`, plus `title/section/label/muted` text helpers if useful.
  - `pub fn hex(color: Color) -> u32` or contrast helper for tests only.

- [ ] **Step 1: Write failing tests** checking exact light/dark hex tokens from the spec, `resolve_mode` for System+dark/light and explicit overrides, and contrast ratios (`text` on `surface` >= 7.0, `muted` on `surface` >= 4.5, semantic colours on `surface` >= 4.5).
- [ ] **Step 2: Run `cargo test -p omnicopy-gui theme` and confirm failure.**
- [ ] **Step 3: Implement palette, mode resolution, `iced_theme`, and widget style helpers** with rounded corners (buttons 8px, cards 12px), subtle borders, hover/pressed/disabled states.
- [ ] **Step 4: Run tests and clippy; confirm pass.**
- [ ] **Step 5: Commit** `feat(gui): add Slate Studio Tokyo Night theme`.

### Task 3: Theme state, system mode and toggle

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs`
- Test: `crates/omnicopy-gui/tests/preferences_ui.rs`, unit tests in `app.rs`

**Interfaces:**
- Consumes: `UiTheme`, `theme::{Mode, resolve_mode, iced_theme}`.
- Produces: `AppState.system_dark: bool`, `AppState::mode(&self) -> Mode`; `Message::SystemThemeChanged(iced::theme::Mode)`, `Message::ToggleTheme`.
- `App::new` returns `(Self, Task<Message>)` requesting `iced::system::theme()`.
- `App::subscription` includes `iced::system::theme_changes().map(Message::SystemThemeChanged)` alongside poll/resize subscriptions.
- `App::theme(&AppState) -> Theme` uses `iced_theme(state.state.mode())`.
- Toggle flips effective mode to explicit `UiTheme::Light`/`Dark`, updates `preferences` + draft, persists via engine.

- [ ] **Step 1: Write failing tests** for default effective mode, System override by OS mode, explicit Light/Dark ignoring OS, toggling from current effective mode and persisting.
- [ ] **Step 2: Confirm failure; implement state/messages/subscription/boot task**; update `main.rs` only if needed (boot tuple is accepted by `iced::application`).
- [ ] **Step 3: Run workspace tests and clippy; confirm pass.**
- [ ] **Step 4: Commit** `feat(gui): wire light/dark theme mode`.

### Task 4: New layout shell and operation panel

**Files:**
- Modify: `crates/omnicopy-gui/src/app.rs` view functions (`view`, `toolbar`, `sidebar_view`, `tabs`, `operation_panel`, `conflict_view`, error banner).
- Test: unit tests in `app.rs` for state reachability where relevant.

**Interfaces:**
- Consumes: `theme::Palette` and style helpers via `let palette = theme::palette(state.mode())`.
- Layout: 56px top bar (brand + segmented Copy/Move + primary Start + theme toggle + On finish/Verify compact); 260px sidebar with "New transfer" card (Source/Target pickers) and "Tasks" card (task list + contextual actions); main area with styled pill tab bar and card-wrapped content.
- Operation panel becomes a card: source/target, overall progress + %, speed/ETA, per-worker rows + bars with speed, stats, controls; empty state when no task.
- Conflict banner and error message styled as alert cards.

- [ ] **Step 1: Add a view smoke test/assertions** that key labels exist in model state or helpers where testable; ensure existing layout tests still pass.
- [ ] **Step 2: Rebuild top bar, sidebar, tabs, content cards** with palette styles and new hierarchy; keep every existing Message hookup.
- [ ] **Step 3: Restyle operation panel, conflicts, error banner**.
- [ ] **Step 4: Run workspace tests, clippy, fmt; launch smoke.**
- [ ] **Step 5: Commit** `feat(gui): redesign layout shell`.

### Task 5: File list and secondary tabs restyle

**Files:**
- Modify: `crates/omnicopy-gui/src/views/file_list.rs`, `views/target_tab.rs`, `views/status_tab.rs`, `views/log_tab.rs`, `views/about.rs`, `app.rs` (`options_view`, `status_view`, `log_view`, `about_view`).

**Interfaces:**
- Consumes: palette tokens/styles from `theme.rs`.
- File list: card container, muted uppercase header, row hover/selection using palette tokens, verified green from palette, detail panel styled, resize handles/scrollbar/auto-scroll behaviour unchanged.
- Options/Status/Target/Log/About: card layouts, metric rows/tiles, ghost buttons, consistent paddings/typography.

- [ ] **Step 1: Update file list colours/styles** to use the palette (replace hard-coded old colors); keep column resizing, ellipsis, selection and auto-scroll tests passing.
- [ ] **Step 2: Restyle remaining tabs** and conflict buttons.
- [ ] **Step 3: Run full gate:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, manual script, GUI smoke launch in light and dark.
- [ ] **Step 4: Update spec status / changelog note.** Commit `feat(gui): polish views with Slate Studio styling`.

## Verification

- All existing 163+ tests pass plus new theme/preference tests.
- Clippy/fmt clean.
- Installed Linux release rebuilt and smoke-launched; UI screenshot if Wayland tooling allows.

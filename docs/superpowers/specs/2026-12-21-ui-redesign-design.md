# OmniCopy UI redesign — Slate Studio (light/dark)

Status: approved and implemented.

## Intent

The current GUI uses iced's default dark theme with unstyled widgets: a flat
toolbar row of default buttons, a plain sidebar, default progress bars and no
clear visual hierarchy. The result reads as a prototype and feels dated.

Goal: a modern, simple, calm desktop utility look ("Slate Studio") with first
class light and dark modes, built with iced 0.14 custom themes/styles and a
light layout reorganisation. All existing functionality stays intact.

## Direction chosen

- Visual direction: **Slate Studio** — neutral slate surfaces, one restrained
  blue/indigo accent, soft rounded cards, subtle borders, clear typographic
  hierarchy.
- Scope: **theme + component styles + layout redesign** (toolbar/sidebar/tabs
  and panels reorganised; all actions remain reachable).
- Design references: *theme-factory* palettes (Modern Minimalist structure,
  Tech Innovation accent, Arctic Frost cool neutrals).

## Alternatives considered

1. **Arctic Frost** — cool ice-blue/steel palette; technical and crisp, but
   colder and more saturated than needed for long copy sessions.
2. **Minimal Mono** — near-monochrome utility; extremely quiet, but loses the
   useful green/red/blue semantics of transfer status.
3. **Slate Studio (chosen)** — neutral surfaces keep attention on progress and
   status colours; a single accent gives clear primary actions; works well in
   both light and dark.

## Palette

Dark mode is based on **Tokyo Night** (`#1a1b26` family) with accessible muted
and semantic colours; light mode is an adapted Tokyo Night Day palette that
keeps the same cool indigo/cool-grey character on light surfaces.

Semantic tokens, defined for both modes in `crates/omnicopy-gui/src/theme.rs`:

| Token            | Light     | Dark      |
|------------------|-----------|-----------|
| `bg`             | `#EEF0F5` | `#16161E` |
| `surface`        | `#FFFFFF` | `#1A1B26` |
| `surface_alt`    | `#E6E9F2` | `#24283B` |
| `border`         | `#D3D8E6` | `#3B4261` |
| `text`           | `#1A1B26` | `#C0CAF5` |
| `text_muted`     | `#646B8F` | `#8F99C2` |
| `accent`         | `#2563EB` | `#7AA2F7` |
| `accent_hover`   | `#1D4ED8` | `#89B4FA` |
| `success`        | `#4F7A28` | `#9ECE6A` |
| `warning`        | `#8C6C3E` | `#E0AF68` |
| `danger`         | `#C92A4E` | `#F7768E` |
| `info`           | `#007197` | `#7DCFFF` |
| `selection`      | accent @ 12% | accent @ 20% |

- Tokyo Night accents reused for secondary hints: purple `#BB9AF7` (dark) /
  `#7847BD` (light), orange `#FF9E64` (dark) / `#B15C00` (light).
- Light/dark default follows the system (`iced::system::theme()` or window
  theme subscription), with a toolbar toggle (☀/☾) that overrides and is
  persisted in preferences (`ui_theme`: system/light/dark, serde default).
- Contrast: body text >= 7:1 on surfaces; muted text >= 4.5:1; status colours
  chosen for >= 4.5:1 on their backgrounds.

## Layout

```
┌────────────────────────────────────────────────────────────────────┐
│ [logo] OmniCopy          Copy | Move      [Light/Dark] [→ Start]   │ top bar
├──────────────┬─────────────────────────────────────────────────────┤
│ NEW TRANSFER │  File list  Target  Options  Status  Log  About     │
│ Source  ...  │ ┌─────────────────────────────────────────────────┐ │
│ Target  ...  │ │ Operation card: source → target, overall bar    │ │
│ [Start]      │ │ per-worker bars: file · bytes · % · speed       │ │
│              │ │ stats pills · Pause Resume Skip Stop Verify     │ │
│ TASKS        │ └─────────────────────────────────────────────────┘ │
│ ▸ Done #12   │ ┌─────────────────────────────────────────────────┐ │
│ ▸ Copying #11│ │ File list table (resizable, ellipsis, verified) │ │
│ [actions]    │ │ ...                                             │ │
└──────────────┴─────────────────────────────────────────────────────┘
```

- **Top bar** (56px): brand mark + title; segmented Copy/Move control; primary
  `Start` button; theme toggle and compact On-finish/Verify controls on the
  right. Removes the crowded row of default buttons from the old toolbar.
- **Sidebar** (260px): "New transfer" card (Source picker, Target picker,
  Start) and "Tasks" list with state chips; contextual task actions (Delete,
  Retry, Export, Save checksums, Verify from clipboard, Cancel, Clear history)
  grouped in a card below.
- **Content**: pill/segmented tab bar; each tab sits in a rounded surface
  card. File List shows the operation card above the table when a task is
  active, otherwise a friendly empty state.
- **File list**: keep current resizable columns, ellipsis, selection detail,
  auto-scroll, verified highlighting; restyle header as muted uppercase,
  row hover/selection, consistent column paddings.
- **Other tabs**: Options as row cards with labels/descriptions; Target as
  lists with ghost action buttons; Status as metric tiles; Log as chart card;
  About as info card.

## Components

Custom iced styles (functions in `theme.rs`) for:
- `button`: primary (accent, white text, radius 8), secondary/ghost (surface or
  transparent, border subtle, hover surface_alt), destructive (danger tint),
  segmented tab (selected accent-tinted).
- `container`: app background, card (surface + border + radius 12 + padding),
  sidebar card, pill/chip.
- `text`: title/section/label/muted helpers (weight/colour/size).
- `checkbox` and `progress_bar`: accent colour, rounded track and bar.
- `scrollable`: subtle thumb matching border colour.
- `text_input` if used later.

## Constraints and non-goals

- Keep Rust/iced 0.14, no new heavy dependencies; no external icon font
  required (use simple text glyphs/labels).
- Keep the existing dev hooks (`OMNICOPY_SOURCE_DIR`, `OMNICOPY_START_TAB`,
  `OMNICOPY_FAKE_ROWS`) working.
- Do not alter engine/CLI semantics; only preferences may gain the optional
  `ui_theme` field with `#[serde(default)]`.
- Non-goals: animations, custom window decorations, mobile/responsive layout,
  new transfer features.

## Verification

- Unit tests for theme mode resolution/contrast helpers, preference
  round-trip, and layout/state behaviour.
- `cargo fmt --all -- --check`, clippy with `-D warnings`, full workspace tests.
- Manual smoke launch in light and dark modes; screenshot check if Wayland
  allows, otherwise verify via the browser-ready screenshot tooling/dev hooks.

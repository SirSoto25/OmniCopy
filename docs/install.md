# Install

Stable builds are attached to the
[GitHub Releases](https://github.com/SirSoto25/OmniCopy/releases/latest) page.
Rolling Windows and macOS builds from `main` are published as prereleases under
the `windows-latest` and `macos-latest` tags.

## Linux

Download `omnicopy-<version>-x86_64-unknown-linux-gnu.tar.gz` from the release
page and extract it:

```bash
tar -xzf omnicopy-0.1.4-x86_64-unknown-linux-gnu.tar.gz
cd omnicopy-0.1.4-x86_64-unknown-linux-gnu
./bin/omnicopy-gui
```

To add a launcher for the current user:

```bash
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps
cp bin/* ~/.local/bin/
sed "s|^Exec=omnicopy-gui|Exec=$HOME/.local/bin/omnicopy-gui|" \
  share/applications/omnicopy.desktop > ~/.local/share/applications/omnicopy.desktop
cp share/icons/hicolor/scalable/apps/omnicopy.svg ~/.local/share/icons/hicolor/scalable/apps/
```

The `sed` step is the important one: desktop launchers often run with a
restricted `PATH` that does not include `~/.local/bin`, so the launcher must
point at the absolute path of the GUI binary. If the launcher says
"program not found" (`omnicopy-gui`), that is the cause.

The GUI needs X11 or Wayland and a GPU with a working driver. The CLI runs
headless.

## Windows

Download `omnicopy-<version>-x86_64-pc-windows-msvc.zip` from Releases (or the
rolling `windows-latest` prerelease), extract it anywhere and run
`omnicopy-gui.exe`. No installer and no administrator rights are needed. The
binary is unsigned, so SmartScreen may show a warning; choose
**More info → Run anyway** only if you trust the release checksum.

Add the folder to `PATH` to use `omnicopy.exe` from a terminal.

## macOS

Download `omnicopy-<version>-universal-apple-darwin.tar.gz` (universal binary
for Apple Silicon and Intel), extract it and run `bin/omnicopy-gui`:

```bash
tar -xzf omnicopy-0.1.4-universal-apple-darwin.tar.gz
cd omnicopy-0.1.4-universal-apple-darwin
./bin/omnicopy-gui
```

The binary is unsigned. If Gatekeeper blocks it, open **System Settings →
Privacy & Security** and choose **Open Anyway**, or remove the quarantine
attribute first:

```bash
xattr -dr com.apple.quarantine omnicopy-0.1.4-universal-apple-darwin
```

The CLI is `bin/omnicopy`. Add `bin` to `PATH` to use it from a terminal.

## Portable mode

Everything OmniCopy stores (database, lock and preferences) lives in the OS
data directory. To keep a copy self-contained, launch it with a separate data
directory:

```bash
omnicopy-gui   # uses the OS default
omnicopy copy SRC DST --data-dir ./data
```

The CLI accepts `--data-dir` on every subcommand.

## Build from source

```bash
git clone https://github.com/SirSoto25/OmniCopy.git
cd OmniCopy
cargo build --release
./target/release/omnicopy-gui
```

Linux builds need `libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev
libxrandr-dev libxi-dev libgl1-mesa-dev`. Windows and macOS need the stable
Rust toolchain and the platform build tools (MSVC Build Tools on Windows, Xcode
Command Line Tools on macOS).

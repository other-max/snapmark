# Contributing to Snapmark

Thanks for helping. Bug reports, fixes and small features are all welcome. For anything
bigger, please open an issue first so we can agree on the approach.

## Build

You need [Rust](https://rustup.rs) 1.85 or later.

**Linux** (Debian, Ubuntu or Pop!_OS):

```sh
sudo apt install libxkbcommon-dev libwayland-dev libudev-dev libinput-dev \
  libdbus-1-dev libfontconfig-dev libfreetype-dev
cargo build --release
./target/release/snapmark          # bind this to a key to try it
cargo install cargo-deb && cargo deb   # optional: a .deb in target/debian/
```

**macOS**: install the Xcode Command Line Tools (`xcode-select --install`), then
`cargo build --release`, or `macos/bundle.sh` for a `Snapmark.app` (ad-hoc signed, or with your
certificate when `SIGN_P12` is set).

**Windows**: install Rust with the MSVC toolchain (rustup's default, which
asks for the Visual Studio Build Tools), then `cargo build --release`. The result is
`target\release\snapmark.exe`; `build.rs` embeds the icon from `windows/snapmark.ico`.
Build on Windows: a cross-build from Linux has no icon, and its tray app won't start.

## Check your change

CI runs these, so run them before you open a pull request:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run --example render_test -- out.png   # renders every annotation; look at out.png
```

The editor's state machine (what a press, drag, release or key does) is tested in
`src/editor/tests.rs` without a desktop. Anything about drawing on screen, mouse feel or a
real monitor setup still needs a hand test: say in the pull request what you tried.

In a debug build, `SNAPMARK_DEBUG_REGION="x,y,w,h" cargo run` opens with that region and a
few sample annotations already drawn.

## How the code is laid out

| Path | What it does |
|---|---|
| `src/main.rs` | Command line: `snapmark`, `--shot`, `--help`, `--version`. |
| `src/lib.rs` | One capture from start to finish: capture, edit, then save and copy. |
| `src/platform/` | Everything platform-specific: capture, clipboard, notifications (`linux/`, `macos/`, `windows/`, one interface in `mod.rs`). `layout.rs` turns Windows' pixel monitor positions into logical ones. |
| `src/editor/` | The overlay: state and rendering (`mod.rs`), mouse and keys (`input.rs`), toolbar and canvases (`view.rs`), tiles and cropping (`image.rs`). |
| `src/model.rs` | Annotations and their geometry: hit tests, handles, arrow curves. |
| `src/render.rs` | Draws annotations with tiny-skia and cosmic-text, for the screen and the export alike. |
| `src/tools.rs` | The tool table: one row per tool (label, icon, config name, default key). |
| `src/keys.rs` | Single-key shortcuts by physical key position, the left-handed mirror, `[keys]` rebinding. |
| `src/config.rs` | `config.toml` and the remembered per-tool settings. |
| `src/export.rs` | Drop shadow, PNG encoding, saving without overwriting. |
| `config.example.toml` | Every setting, documented. It is also the file the macOS app writes for you. |

Coordinates in the editor are logical desktop units. Each monitor's image has a
pixels-per-unit scale, and the region is rendered at the highest scale it touches.

## Releases

Bump `version` in `Cargo.toml`, add a section to `CHANGELOG.md`, then push a tag such as
`v0.3.0`. The *Release* workflow builds every platform and publishes the `.deb`, the
macOS app and the Windows `.exe`, plus `appcast.xml`, the Sparkle feed that installed Mac
copies update from (needs the `SPARKLE_ED_PRIVATE_KEY` secret; see
[macos/README.md](macos/README.md)). The tag must be `v` plus the `Cargo.toml` version, and
`CHANGELOG.md` needs a `## <version>` section (it becomes the Mac release notes):
`macos/appcast.sh` stops otherwise. Linux copies find the release through GitHub's API
(`src/updates.rs`). A tag with a suffix, such as `v0.3.0-rc.1`, publishes a prerelease for
testers instead, with no Mac feed: it never becomes the "latest" release that the Linux
install script and both updaters read.

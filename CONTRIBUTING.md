# Contributing to livTvee

Thanks for helping. This guide covers how to set up, what a good change looks like, and how it
gets merged.

## Ground rules

- Be kind and assume good intent. The [Code of Conduct](CODE_OF_CONDUCT.md) applies everywhere.
- **Security problems go to [SECURITY.md](SECURITY.md)**, never into a public issue.
- **No piracy.** livTvee plays streams that services publish, using the user's own account where
  one is needed. We won't accept changes that bypass DRM, share accounts, defeat geo-restrictions
  or bundle third-party stream lists we have no right to redistribute.
- **No secrets in the repo.** Never commit tokens, `credentials.json`, `settings.json` or logs
  with personal data in them. `.gitignore` covers the usual files.

## Setting up

1. Install the latest stable Rust with [rustup](https://rustup.rs/) on Windows 10 or 11.
2. Install [ffmpeg](https://ffmpeg.org/download.html) and put it on your `PATH`.
3. Build and run:

   ```powershell
   cargo run            # debug build, logs to the console
   cargo run --release  # optimised; logs to %LOCALAPPDATA%\livtvee\livTvee\data\logs\
   ```

Useful while developing:

| Variable | Effect |
|---|---|
| `RUST_LOG=livtvee=debug` | More logging |
| `LIVTVEE_AUTOPLAY=sam:IN2100002GD` | Start playing a channel immediately |
| `LIVTVEE_START_TAB=guide` | Open a page at launch (`guide`, `jio`, `samsung`, `hd`, `streaming`, `favourites`, `settings`, `signin`) |
| `LIVTVEE_IPTV_DIR=<folder>` | Folder of real iptv-org API files, for the ignored iptv-org tests |

## Before you open a pull request

Run the same checks as CI. All four must pass:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Network-dependent tests are `#[ignore]`d. If you touched a provider, the proxy or the player, also
run `cargo test -- --ignored` (it needs internet access and ffmpeg; some tests need a JioTV
sign-in).

## What a good change looks like

- **Small and focused.** One fix or feature per pull request. Open an issue first for anything
  big, so we can agree on the approach before you spend time on it.
- **Tested.** Parsers, formatters and pure logic get unit tests next to the code
  (`#[cfg(test)] mod tests`). Bug fixes get a test that would have caught the bug.
- **Backwards-compatible settings.** New `AppSettings` fields must use `#[serde(default)]`.
  Never rename or retype an existing field, or users' saved settings will stop loading.
- **The UI follows the design system.** Use the tokens and painters in `src/theme.rs` (colours,
  `FS_*` type sizes, `R_*` radii, `SP_*` spacing, `paint_glass`…) rather than raw values. No
  outlines on cards; hover and focus are shown with lift, glow and fill. Motion must respect
  `theme::system_prefs().reduce_motion`, and transparency must respect `.transparency`.
- **Accessible.** Keep text contrast at WCAG AA or better, give icon-only buttons a tooltip and
  an accessible label, and make sure everything works from the keyboard.
- **Plain error messages.** Tell the user what happened and what to do next. Never show raw
  provider responses.

## Code map

| Path | What's there |
|---|---|
| `src/main.rs` | Entry point: logging, runtime, HTTP client, proxy, window |
| `src/ui.rs` | `LivTveeApp`: pages, sidebar, title bar, player screens, HUD, shortcuts |
| `src/ui_guide.rs`, `src/ui_settings.rs` | The TV guide, Settings and sign-in screens |
| `src/theme.rs` | Design tokens, glass and glow painters, icons, loader, motion helpers |
| `src/player.rs` | Native player: ffmpeg process, frames, audio, A/V sync |
| `src/proxy.rs` | Local `127.0.0.1` proxy: HLS rewriting, DASH and Widevine relay, player pages |
| `src/webview_drm.rs`, `src/shaka_html.rs` | Embedded WebView2 player for DRM channels |
| `src/linux_drm.rs` | The same player on Linux: hosts a Chrome, Edge or Brave window inside the app |
| `src/streaming.rs` | The streaming services whose websites open in the same embedded player |
| `src/samsung.rs`, `src/jiotv.rs`, `src/iptv.rs`, `src/xmltv.rs` | Provider clients and parsers |
| `src/models.rs`, `src/store.rs` | Shared types and the JSON files on disk |
| `assets/` | Bundled Shaka Player, hls.js and the Inter font (see THIRD_PARTY_NOTICES.md) |

How a channel plays:

- **Non-DRM channels** go through the local proxy, which adds the provider's headers and tokens.
  ffmpeg decodes them into frames that egui draws.
- **Widevine channels** play in an embedded WebView2 page (Shaka Player). The page fetches its
  manifest, segments and licence through the same proxy.

## Commit messages and pull requests

- Write commit subjects in the imperative, under ~72 characters ("Fix guide scrolling on small
  windows").
- In the pull request, say what changed, why, and how you tested it. Include before and after
  screenshots for UI changes.
- Add a line to `CHANGELOG.md` under **Unreleased**.

## Licensing of contributions

By submitting a contribution, you agree that it is dual-licensed under the
[MIT](LICENSE-MIT) and [Apache-2.0](LICENSE-APACHE) licences, like the rest of the project,
without additional terms. Third-party code must come under a compatible licence and be listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<div align="center">

# livTvee

**Live TV, beautifully. Samsung TV Plus, JioTV and thousands of free channels in one fast,
native Windows app.**

[![CI](https://github.com/habitual69/livTvee/actions/workflows/ci.yml/badge.svg)](https://github.com/habitual69/livTvee/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
![Platform: Windows 10 | 11](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6.svg)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20egui-B7410E.svg)

[Features](#features) · [Install](#install) · [Build](#build-from-source) · [Privacy](#where-your-data-lives) · [Contributing](#contributing)

<img src="docs/screenshots/windows/player.png" alt="livTvee playing a live channel, with the frosted-glass player controls over the video" width="900">

</div>

## Why livTvee?

Watching live TV on a PC usually means juggling a browser tab, a phone app and a media player full
of hand-found playlists. livTvee puts them all in one library, with one TV guide and a player that
feels like a living-room TV, not a web page.

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/windows/discover.png" alt="Discover page with a featured live programme, Continue watching row and channel cards">
      <p align="center"><b>Discover</b><br>What's on now, and pick up where you left off</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/windows/guide.png" alt="TV guide timeline with a red now marker and programme blocks across channels">
      <p align="center"><b>TV guide</b><br>One timeline across every source, with reminders</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/windows/channels.png" alt="Channel browser with large artwork cards, category chips and a channel details panel">
      <p align="center"><b>Browse</b><br>Big artwork, categories, regions and instant details</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/windows/loader.png" alt="Player starting a channel, showing the channel artwork and an activity indicator">
      <p align="center"><b>tvOS-style loading</b><br>The same calm look in every player</p>
    </td>
  </tr>
</table>

### On Android TV

The Android TV app has the same sources, guide and player, in the style of the Apple TV app on
tvOS 18. Everything works with the D-pad.

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/discover.png" alt="Android TV Discover page with the programme on now, a Watch live button and the channel logo">
      <p align="center"><b>Discover</b><br>What's on now, one button to watch</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/rows.png" alt="Up Next row with progress bars and a JioTV row of numbered channel cards">
      <p align="center"><b>Up Next and numbered rows</b><br>Big channel numbers, what's on beside each</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/sidebar.png" alt="Floating glass sidebar with Search, Discover, Guide, Favourites, the channel sources and Settings">
      <p align="center"><b>Floating sidebar</b><br>Press Left to reach every page</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/channels.png" alt="Samsung TV Plus page with categories down the left and a grid of channel cards">
      <p align="center"><b>Browse</b><br>Categories, regions and languages for every source</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/guide.png" alt="TV guide with day and time-of-day buttons, source filters and a programme timeline">
      <p align="center"><b>TV guide</b><br>Jump to today, tonight or tomorrow</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/android-tv/player.png" alt="Player overlay showing the channel, the programme with its progress, what's next and the player buttons">
      <p align="center"><b>Player</b><br>Now and next, quality, audio and a sleep timer</p>
    </td>
  </tr>
</table>

> **Disclaimer.** livTvee is an independent, unofficial client. It is not affiliated with,
> endorsed by or connected to Samsung, Jio Platforms / Reliance, iptv-org or any broadcaster.
> All trademarks belong to their owners. livTvee hosts no streams and contains no content: it
> plays streams the services publish, using **your own** account where one is needed. You are
> responsible for complying with each service's terms and with the law where you live. Some
> services are only available in certain countries.

## Features

| | |
|---|---|
| 📺 **Three sources, one library** | **Samsung TV Plus** (free, many regions) · **JioTV** (sign in with an SMS code, with catch-up) · **Free IPTV** from [iptv-org](https://github.com/iptv-org/iptv) by country, plus your own **M3U playlists** with XMLTV guides |
| 🗓️ **TV guide** | A timeline across all providers, programme details, "up next", and **reminders** that tell you when a show starts |
| ▶️ **A real player** | Native HLS, AES-128 HLS, MPEG-TS and MP4 playback; Widevine DRM in an embedded WebView2 player; quality and audio-track choice; sleep timer; fullscreen; mini player |
| ⌨️ **Keyboard first** | ↑/↓ change channel · type a number to tune · Backspace for the last channel · Space, M, +/− · F/F11 fullscreen · `?` lists every shortcut |
| ⭐ **Everyday comforts** | Favourites, Continue watching, Ctrl+K search, resume the last channel at launch, remembered volume |
| ✨ **Frosted-glass design** | An Apple TV–inspired interface with the Inter typeface, artwork-tinted backgrounds, smooth motion and a custom title bar |
| ♿ **Accessible** | Follows Windows' *Animation effects* and *Transparency effects* settings; WCAG AA text contrast; full keyboard control |
| 🔒 **Private** | No accounts of its own, no telemetry; your data stays on your PC |

## Requirements

| | |
|---|---|
| OS | Windows 10 (1809+) or Windows 11, 64-bit. The frosted window backdrop needs Windows 11. |
| ffmpeg | `ffmpeg` on your `PATH`, **or** `ffmpeg.exe` placed next to `livtvee.exe`. Needed for every non-DRM channel. Get a build from [ffmpeg.org](https://ffmpeg.org/download.html). |
| WebView2 | The Microsoft Edge WebView2 Runtime, which is preinstalled on Windows 10/11. Needed only for DRM channels. |

## Install

1. Download the latest `livtvee-<version>-windows-x64.zip` from the
   [Releases](../../releases) page and unzip it anywhere.
2. Make sure ffmpeg is available (see Requirements).
3. Run `livtvee.exe`.

No installer and no admin rights are needed.

## Build from source

You need the latest stable [Rust toolchain](https://rustup.rs/) on Windows.

```powershell
git clone https://github.com/habitual69/livTvee.git
cd livTvee
cargo run --release
```

| Command | What it does |
|---|---|
| `cargo build --release` | Builds `target\release\livtvee.exe` |
| `cargo test` | Runs the unit tests (network tests are `#[ignore]`d) |
| `cargo test -- --ignored` | Also runs the network tests. Needs internet access and, for some, ffmpeg or a JioTV sign-in |
| `cargo fmt --check` / `cargo clippy --all-targets -- -D warnings` | The checks CI enforces |

## Where your data lives

Everything is stored locally in `%LOCALAPPDATA%\livtvee\livTvee\data\`:

| File | Contents |
|---|---|
| `settings.json` | Preferences, favourites, recents, playlists and reminders |
| `credentials.json` | JioTV session tokens (only if you sign in) |
| `device_id.txt` | A random ID that JioTV uses to identify this device |
| `iptv-org\` | Cached iptv-org catalogue and guides (refreshed every 24 hours) |
| `logs\livtvee.log` | The log of the latest run (release builds) |

livTvee has no analytics, telemetry or update check. It only contacts the services you use,
when you use them:

| Service | Hosts | Used for |
|---|---|---|
| Samsung TV Plus | `i.mjh.nz`, `jmp2.uk`, Samsung CDNs | Catalogue, guide, streams |
| JioTV | `*.jio.com` | Sign-in, channels, guide, playback, licences |
| iptv-org | `iptv-org.github.io` | Free channel catalogue |
| epgshare01 | `epgshare01.online` | Guides for free channels |
| Your playlists and their streams | Whatever URLs you add or the catalogue lists | Playlists, guides, video |

All streams pass through a small proxy inside the app that listens on `127.0.0.1` only. Signing
out of JioTV in Settings deletes the stored tokens.

## Configuration

Almost everything is set in **Settings** inside the app. A few environment variables help with
development and troubleshooting:

| Variable | Effect |
|---|---|
| `RUST_LOG` | Log level filter, e.g. `RUST_LOG=livtvee=debug` (default `info`) |
| `LIVTVEE_AUTOPLAY` | Play a channel at launch, e.g. `sam:IN2100002GD` or `jio:143` |
| `LIVTVEE_START_TAB` | Open a page at launch: `guide`, `jio`, `samsung`, `hd`, `favourites`, `settings` or `signin` |

## Troubleshooting

- **"Failed to launch ffmpeg"**: install ffmpeg, or put `ffmpeg.exe` next to `livtvee.exe`.
- **A free IPTV channel won't play**: many public streams go offline. livTvee hides a channel that
  failed for the rest of the session; use *Show N offline* above the list to bring them back.
- **DRM channels show a blank player**: install or repair the
  [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
- **Anything else**: check `%LOCALAPPDATA%\livtvee\livTvee\data\logs\livtvee.log` and attach it to
  a bug report, after removing anything personal.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it includes a map of
the code. Open work is tracked in the issue tracker. Everyone taking part is expected to follow
the [Code of Conduct](CODE_OF_CONDUCT.md).

Report security problems privately, as described in [SECURITY.md](SECURITY.md), not in public
issues.

## License

livTvee is dual-licensed under either of

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option. Unless you explicitly state otherwise, any contribution you intentionally submit
for inclusion is dual-licensed as above, without any additional terms or conditions.

Bundled third-party components (Shaka Player, hls.js, the Inter typeface) keep their own
licences; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

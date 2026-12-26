# Changelog

All notable changes to livTvee are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Linux: protected (Widevine) JioTV channels play inside the livTvee window. This needs Google
  Chrome, Microsoft Edge or Brave, and X11 or XWayland. Protected Samsung TV Plus channels open
  there too, but the ones tried so far didn't play: their licence server refused, or the browser
  didn't support their protection.
- JioTV catch-up plays protected programmes in the built-in player.
- Streaming page: open the SonyLIV, ZEE5 and JioHotstar websites inside livTvee on Windows and
  Linux, and sign in there with your own subscription. On macOS they open in your browser.

### Changed

- The volume starts at 50% instead of 85%, or 100% on protected channels. Protected channels now
  remember the volume you set.

### Fixed

- Catch-up no longer switches to the live channel when its link expires, or when you change the
  quality.
- Protected streams keep playing after a pause longer than two minutes.
- Linux and macOS: Korean channel names, and other text in scripts such as Hindi, Tamil or Arabic,
  no longer show as empty boxes. On Linux the fonts for them must be installed.
- After one protected channel failed, later ones didn't try again until livTvee was restarted.

## [0.2.1] - 2026-12-22

### Added

- Android TV: in-app updates. When a new version is out, livTvee says so a few seconds after it
  starts and offers to update. It downloads the APK, checks it against the release's SHA-256
  checksum and opens Android's installer. Settings has an Updates section to check now, see the
  download progress and turn automatic checks off.

  Updating from 0.2.0 to 0.2.1 is still a manual install; from 0.2.1 on, livTvee tells you
  about every new version.

## [0.2.0] - 2026-12-22

### Added

- **livTvee for Android TV**: a native app (Kotlin, Compose for TV, Media3) with the same three
  sources as the desktop: Samsung TV Plus, JioTV and free IPTV (iptv-org and your own M3U
  playlists).
  - JioTV sign-in with an SMS code, token refresh, guide, and HLS and Widevine (DASH) playback.
    The sign-in is stored encrypted with an Android Keystore key.
  - Discover with what's on now, Up Next, and a numbered row per source; channel pages with
    categories and regions or languages; search; a TV guide with reminders; favourites.
  - Player with now and next, quality, an audio-track list, Fit/Fill, a sleep timer, channel
    up/down and typed channel numbers. Streams play at up to 1080p.
  - A look based on the Apple TV app on tvOS 18: a floating glass sidebar, a full-width top
    shelf and focus lift. Everything works with the D-pad.
  - One signed, universal APK (ARM and x86, Android 7.0 or later) on every release.
- Screenshots by platform in `docs/screenshots/` (Windows and Android TV).

### Changed

- The release workflow also builds and signs the Android TV APK.

## [0.1.0] - 2026-12-21

### Added

- Samsung TV Plus channels and guide, across regions.
- JioTV sign-in with an SMS one-time code, automatic token refresh, guide and catch-up.
- Free IPTV: the iptv-org catalogue filtered by country, custom M3U playlists (URL or file) with
  optional XMLTV guides, and automatic guides from epgshare01.
- Native playback of HLS, AES-128 HLS, MPEG-TS and MP4 through ffmpeg; Widevine DRM (DASH) in an
  embedded WebView2 player.
- TV guide with programme details, up next and reminders.
- Favourites, recents, Ctrl+K search, resume last channel, remembered volume.
- Keyboard control: channel up/down, typed channel numbers, previous channel, play/pause, mute,
  volume, fullscreen and a shortcut sheet (`?`).
- Sleep timer, quality control, audio-track selection, picture-in-picture mini player.
- Apple TV–inspired frosted-glass interface with the Inter typeface, a custom title bar and window
  controls, a tvOS-style loader in both players, and a sidebar that collapses smoothly.
- Honours Windows' Animation effects and Transparency effects settings.
- Release builds for Windows (x64 and ARM64), macOS (universal app) and Linux (x64).
  Protected (DRM) channels play only on Windows; on macOS and Linux livTvee says so.

### Security

- The local proxy binds to `127.0.0.1` only; upstream tokens never appear in local URLs.
- Settings and credentials are saved atomically. An unreadable settings file is kept as
  `settings.corrupt-<time>.json` instead of being overwritten.

[Unreleased]: ../../compare/v0.2.1...HEAD
[0.2.1]: ../../compare/v0.2.0...v0.2.1
[0.2.0]: ../../compare/v0.1.0...v0.2.0
[0.1.0]: ../../releases/tag/v0.1.0

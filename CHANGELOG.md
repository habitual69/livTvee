# Changelog

All notable changes to livTvee are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2027-01-01

### Added

- Android TV: a first-run setup that asks which languages you watch, which Samsung TV+ regions to
  list and which kinds of channel you like. Each step can be skipped, and Settings → Home →
  "Languages, regions and genres" opens it again.
  - JioTV and free channels are listed only in the chosen languages. Free channels use the
    languages iptv-org lists for them.
  - Samsung TV+ shows only the chosen regions' channels, your own country's first.
  - Discover gains a row per genre in your order, mixing every source.
- Android TV: JioFiber plan channels play. When JioTV says a channel isn't in the plan, the app
  asks again the way the JioTV player SDK does, naming the programme on now.
- Android TV: leaving the app asks "Leave livTvee?" with Cancel and Exit.
- Desktop: JioTV streams are also requested the way the JioTV player SDK does, and channels
  outside the base plan show a PREMIUM badge.

### Changed

- Android TV: Up and Down change channel straight away, even while the player's controls show.
- Android TV: JioTV channels your plan refuses are labelled NOT IN YOUR PLAN, with a plain message
  in the player. Samsung TV+ channels refused outside their region say they are geo-restricted.
- Android TV: search lists other regions' Samsung TV+ channels last.
- Desktop: the sign-in screen asks for the Jio mobile number, ignores a pasted +91 or a leading 0,
  and says JioFiber landline numbers don't work.
- The website's download buttons always point at the newest release.

### Fixed

- Android TV: the player's buffer is capped to the memory the TV gives the app, so HD channels no
  longer run out of memory on TVs with little of it.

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

[Unreleased]: ../../compare/v0.3.0...HEAD
[0.3.0]: ../../compare/v0.2.1...v0.3.0
[0.2.1]: ../../compare/v0.2.0...v0.2.1
[0.2.0]: ../../compare/v0.1.0...v0.2.0
[0.1.0]: ../../releases/tag/v0.1.0

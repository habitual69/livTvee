# Changelog

All notable changes to livTvee are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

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

[Unreleased]: ../../compare/v0.1.0...HEAD
[0.1.0]: ../../releases/tag/v0.1.0

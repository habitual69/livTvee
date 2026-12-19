# Third-party notices

livTvee bundles the following third-party components in its binary. Each keeps its own licence.

## Shaka Player

- Files: `assets/shaka-player.ui.js`, `assets/shaka-player-controls.css`
- Copyright 2016 Google LLC; includes the Closure Library (Copyright The Closure Library Authors)
- Licence: Apache License 2.0 (see `LICENSE-APACHE`)
- Source: https://github.com/shaka-project/shaka-player

## hls.js

- File: `assets/hls.min.js` (version 1.7.5)
- Copyright (c) 2017 Dailymotion
- Licence: Apache License 2.0; the upstream licence text is in `assets/hls.js-LICENSE.txt`
- Source: https://github.com/video-dev/hls.js

## Inter typeface

- Files: `assets/fonts/Inter-Regular.ttf`, `Inter-SemiBold.ttf`, `Inter-Bold.ttf`
- Copyright (c) 2016 The Inter Project Authors
- Licence: SIL Open Font License 1.1; the full text is in `assets/fonts/Inter-LICENSE.txt`
- Source: https://github.com/rsms/inter

## Rust crates

livTvee is built from many open-source Rust crates (egui, eframe, tokio, axum, reqwest, wry, cpal
and others), released under permissive licences such as MIT, Apache-2.0, BSD and Zlib. The full
list with versions is in `Cargo.lock`. To produce a complete licence report:

```powershell
cargo install cargo-about
cargo about generate about.hbs > licenses.html
```

## Not bundled

- **ffmpeg** is not included. livTvee runs the `ffmpeg` you install (or `ffmpeg.exe` placed next
  to `livtvee.exe`). Its licence (LGPL or GPL, depending on the build) applies to that copy.
- **Microsoft Edge WebView2 Runtime** is part of Windows and is not redistributed.

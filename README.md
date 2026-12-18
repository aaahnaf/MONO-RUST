# Mono (Rust + rust-glass)

Black and white music player. The whole UI is drawn by [rust-glass](rust-glass/) (Liquid Glass widgets).

## Build the APK
1. Create a GitHub repo and upload everything in this folder (keep `.github/` at the root).
2. Push to `main`, or open Actions -> Build APK -> Run workflow.
3. Download **Mono-APK** from the run's Artifacts, unzip, install `Mono.apk`.

## Features
Songs / Albums / Artists / playlists ("Lists"), cover thumbnails, shuffle, repeat, seek.
Playback runs in a background service with lock screen and notification controls.
Playlists are saved in the app's private storage.

## Layout
- `src/` Rust app (UI, audio engine, library scanner, Android glue)
- `rust-glass/` vendored rust-glass 0.4.0 with Android patches (event loop, touch scrolling with momentum, surface lifecycle, no clipboard)
- `android/` small Gradle project: NativeActivity host + foreground media service + icons

# Mono (Rust + rust-glass)

Black and white music player drawn with [rust-glass](rust-glass/) Liquid Glass widgets.

1. Create a GitHub repo and upload everything in this folder (keep `.github/` at the root).
2. Push to `main` (or Actions -> Build APK -> Run workflow).
3. Download **Mono-APK** from the run's Artifacts, unzip, install `Mono.apk`.

Music is found in shared storage (Music, Download, ...). Allow the audio permission when asked.
`rust-glass/` is a vendored copy of rust-glass 0.4.0 with small Android patches (event loop, touch scrolling, surface lifecycle, no clipboard).

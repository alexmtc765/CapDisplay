# CapDisplay

A simple rust Windows app that shows your capture card's video in a window and plays its audio.

Top bar has settings for which card to use and what audio device.

### Preview

![app](./assets/preview.png)

### Shortcuts

| Key | Action |
| --- | --- |
| F / F11 / double-click | Fullscreen |
| Esc | Exit fullscreen |
| M | Mute |

### Build

Requires [Rust](https://rustup.rs).

```
cargo build --release
```

The app builds in `target/release/CapDisplay.exe`.

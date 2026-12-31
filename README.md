# CapDisplay

A small Windows app that shows your capture card's video in a window and plays its audio.

You can pick the card, resolution and audio input from the top bar.

| Key | Action |
| --- | --- |
| F / F11 / double-click | Fullscreen |
| Esc | Exit fullscreen |
| M | Mute |

## Build

Requires [Rust](https://rustup.rs).

```
cargo build --release
```

The app ends up at `target/release/CapDisplay.exe`.

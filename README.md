# CapDisplay

A simple app to view your capture cards output on your PC.


### Shortcuts

| Key | Action |
| --- | --- |
| F / F11 / double-click | Fullscreen |
| Esc | Exit fullscreen |
| M | Mute |

### Preview

![app](./assets/preview.png)


### Build

Currently only builds on Windows but this should be really easy to port to Linux or MacOS, feel free to open a PR.

Install [Rust](https://rustup.rs).

Clone and cd into the repo

```
git clone https://github.com/alexmtc765/CapDisplay.git
cd ./CapDisplay
```
Build the project
```
cargo build --release
```

The app builds in `target/release/CapDisplay.exe`.

### License

[MIT](./LICENSE)

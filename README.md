# mbx-ui

A native macOS window onto [mbx](https://mr-boxington.jdx.dev) (mr-boxington), the Rust build cache. It shows which builds are running, what they wait for and what the cache saves, and lets you change mbx's settings. Built with [Rune](https://github.com/anomalyco/rune).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/now-dark.png">
  <img src="docs/now-light.png" alt="The Now screen: CPU, memory and disk, and four running builds with their recent compiles, waiting compiles and current crate">
</picture>

- **Now**: every running build, its last three minutes of compiles, how many are waiting and for how long, and how much of the CPU, memory and disk goes to builds.
- **History**: past builds, with the time spent waiting and compiling, what came from the cache, and why the rest had to compile.
- **Storage**: what fills the disk. Cleanups show what they would delete and ask first.
- **Settings**: the common mbx settings, and a search for the others.

| History | Storage | Settings |
| --- | --- | --- |
| ![Past builds](docs/history.png) | ![Disk use by project](docs/storage.png) | ![mbx settings](docs/settings.png) |

The screenshots use made-up projects.

## Build

You need macOS, a recent stable Rust (built with 1.100) and mbx 2.5 on your `PATH`, or in `~/.local/bin`, `~/.cargo/bin` or Homebrew's folder.

```sh
git clone https://github.com/M0xoo/mbx-ui
cd mbx-ui
cargo build --release
./bundle.sh
open mbx.app
```

The first build compiles Rune, so it takes a while. Drag `mbx.app` to Applications to keep it.

## How it works

The app reads the files mbx keeps in its cache folder and never writes them. Settings go through `mbx settings set`, and cleanups through `mbx gc` and `mbx clean`.

Those files are internal to mbx and can change between versions. This was written against mbx 2.5.1.

A build keeps the number of compile slots it started with, so a new number only applies to builds started afterwards.

## Develop

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo run -- --snap now.png --scene demo-now --scale 2 --settle
```

The tests need mbx installed. They run it with a config and cache of their own, so yours aren't touched. The scenes `demo-now`, `demo-history`, `demo-storage` and `demo-settings` draw the screenshots above; `MBX_UI_DARK=1` or `0` picks the theme.

## Licence

[MIT](LICENSE)

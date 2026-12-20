# DUCKDOCK

A desktop organizer for Windows 11, written from scratch in Rust: fences for your icons, folders you can browse right on the desktop, small plugins, and a pixel duck on a dithered pond.

![DUCKDOCK on a desktop: clock, weather and telemetry plugins, two fences, and the duck wallpaper](docs/screenshot.png)

## Install

1. Download `DUCKDOCK-<version>.zip` from [Releases](https://github.com/xBenKu/duckdock/releases/latest).
2. Unzip it anywhere and start `duckdock.exe`. Nothing else to install.
3. Windows may say it protected your PC, because the program is not signed: choose **More info**, then **Run anyway**.

The menu is under the duck in the tray. To quit, choose **Quit** there: your normal desktop icons come back. Settings are kept in `%APPDATA%\DUCKDOCK`.

## What it does

- **Fences.** Your desktop icons, sorted into boxes on first start. Draw new ones on the empty desktop. Move, resize from any edge, snap to each other, to the same size or to a grid, roll up, stack as tabs.
- **Groups.** Give fences a colour, and let them fade or disappear until you point at them.
- **Folder portals.** A fence that shows a real folder. Open folders inside it, go back with `..`, drag files in and out as in Explorer.
- **Plugins.** Clock, weather, disks, telemetry, and a file search that answers in milliseconds. Each plugin is a separate small program, so one that breaks cannot take the desktop with it. [Write your own](plugins/README.md) in any language.
- **Wallpaper.** A duck on a dithered pond, or a plain sky with the logo. It pauses while hidden or covered.
- **Looks.** Pixel, phosphor or original icons. Green, amber, ice or black and white.
- **Updates.** New releases install themselves, with a note that says what changed. This can be turned off.

DUCKDOCK never moves or deletes your files on its own. Dropping files on a portal moves them the way Explorer would.

## Build

Needs [Rust](https://rustup.rs) on Windows 10 or 11.

```powershell
cargo build --release
python tools/package.py
```

`tools/package.py` builds the program and its plugins and makes the ZIP in `dist/`. `dist/release/` holds the single programs to attach to a release, so that updates reach plugins too.

To publish a version: raise `version` in `Cargo.toml`, add it to [CHANGELOG.md](CHANGELOG.md), run the package script, then attach the ZIP and the files from `dist/release/` to a release tagged `v<version>`. The list items of the release notes become the summary in the update note.

## Tests

```powershell
cargo test
cd plugins/search; cargo test
cd ../native; cargo test
python tests/live.py
```

`tests/live.py` drives a debug build on the real desktop, next to a running copy, with an invented desktop folder and simulated mouse messages. It needs Python with Pillow. `tools/screenshot.py` makes the picture above the same way.

## More

- [PLAN.md](PLAN.md): the design, what is done, and measurements.
- [CHANGELOG.md](CHANGELOG.md)
- [plugins/README.md](plugins/README.md): how plugins work.

## Licence

[MIT](LICENSE). The VT323 font is by Peter Hull, under the SIL Open Font License ([assets/OFL.txt](assets/OFL.txt)).

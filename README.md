<div align="center">

<img src="docs/duck.gif" alt="A pixel duck breathing and blinking on a dithered pond" width="460">

# DUCKDOCK

**Your desktop, tidy. With a duck.**

Fences for your icons, folders you can browse on the desktop, a search that answers before you finish typing,<br>
and a terminal look that is nice to stare at. For Windows 11. Free, no account, no ads, no Electron.

**[⬇ Download](https://github.com/xBenKu/duckdock/releases/latest)** · [Plugins](plugins/README.md) · [What's new](CHANGELOG.md)

</div>

![A desktop with clock, weather, telemetry and icon fences around the duck](docs/screenshot.png)

## Start it, and the mess is gone

On the first start DUCKDOCK sorts your desktop into fences. It knows [over 500 popular games and programs](assets/programs.json), so Steam lands with the launchers and Photoshop with the art tools. Your files stay exactly where they are: a fence is only a view.

Don't like it? Quit, and your old desktop is back.

## Folders, right on the desktop

| Folder portals | Search | Tabs and groups |
|---|---|---|
| ![A fence showing the inside of a music folder](docs/portal.png) | ![Search results for the word duck](docs/search.png) | ![A pink fence with three tabs](docs/groups.png) |
| Open folders inside a fence, go back with `..`, drag files in and out like in Explorer. | Finds any file by name. 2.1 million names in 1 to 7 ms on the author's PC. | Stack fences as tabs. Give groups a colour, or let them fade until you point at them. |

## Pick your look

![The pink look, with a dot matrix clock and the small logo wallpaper](docs/pink.png)

Green, amber, ice, pink, or black and white. Pixel, phosphor or original icons. Four wallpapers: the duck on its pond, a big logo, a small one in the corner, or just the sky. They move slowly, and pause when a full-screen window covers them.

## A clock for every mood

![Six clock styles: ascii, digits, solid, dots, bars and words](docs/clocks.png)

Click the clock to change its style. Pull its edge to make it huge. Weather, disks and a telemetry terminal come along too, and each one is a small separate program that takes 1 or 2 MB. [Write your own](plugins/README.md) in any language: print a line of JSON, get a fence.

## The small things

- **Snapping** to other fences, to their size, to the screen or to a grid, with lines that show what you hit
- **Double-click** the empty desktop to hide everything, and again to bring it back
- **Draw** a new fence anywhere on the empty desktop
- **Lists like `dir`,** with sizes and dates, for folders and any other fence
- **Fits your screen:** follows the scaling of each monitor, with an interface size from 80% to 150% and icons from 16 to 64 pixels
- **Roll up** a fence to its title, and point at it to peek inside
- **Light:** about 35 MB of memory and under 1% of the processor. The file search adds about 3 MB, and more only while you search or while it reads the disks
- **Updates itself,** and tells you what changed. You can turn that off

![The settings window](docs/settings.png)

## Install

1. Download `DUCKDOCK-<version>.zip` from [Releases](https://github.com/xBenKu/duckdock/releases/latest).
2. Unzip it anywhere and start `duckdock.exe`. Nothing else to install.
3. Windows may say it protected your PC, because the program is not signed: choose **More info**, then **Run anyway**.

Click the duck in the tray for settings (or start `duckdock.exe` again), right-click it for the menu. DUCKDOCK starts with Windows from then on; the welcome note and the settings can turn that off. To quit, right-click the duck and choose **Quit**. Settings are kept in `%APPDATA%\DUCKDOCK`. To remove it, turn off **Start with Windows** in the settings, quit, and delete the folder.

**What it does with your files:** nothing on its own. Files move only when you drag them in or out of a folder portal, the way Explorer would. **What it sends:** it asks GitHub about new versions, and the weather plugin sends the city you typed to open-meteo.com. That is all.

---

<details>
<summary><b>Build it yourself</b></summary>

Needs [Rust](https://rustup.rs) on Windows 10 or 11.

```powershell
cargo build --release
python tools/package.py
```

`tools/package.py` builds the program and its plugins and makes the ZIP in `dist/`. `dist/release/` holds the single programs to attach to a release, so that updates reach plugins too.

To publish a version: raise `version` in `Cargo.toml`, add it to [CHANGELOG.md](CHANGELOG.md), run the package script, then attach the ZIP and the files from `dist/release/` to a release tagged `v<version>`. The list items of the release notes become the summary in the update note.

### Tests

```powershell
cargo test
cd plugins/search; cargo test
cd ../native; cargo test
python tests/live.py
```

`tests/live.py` drives a debug build on the real desktop, next to a running copy, with an invented desktop folder and simulated mouse messages. It needs Python with Pillow. `tools/screenshot.py` makes the pictures above the same way.

The design, what is done and measurements are in [PLAN.md](PLAN.md).

</details>

Written from scratch in Rust. [MIT licence](LICENSE). The VT323 font is by Peter Hull, under the SIL Open Font License ([assets/OFL.txt](assets/OFL.txt)).

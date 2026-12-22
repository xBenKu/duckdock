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

Click the clock to change its style. Pull its edge to make it huge. Weather, disks and a telemetry terminal come along too, and each one is a small separate program that takes 1 to 9 MB. [Write your own](plugins/README.md) in any language: print a line of JSON, get a fence.

## The small things

- **Snapping** to other fences, to their size, to the screen or to a grid, with lines that show what you hit
- **Double-click** the empty desktop to hide everything, and again to bring it back
- **Draw** a new fence anywhere on the empty desktop (can be turned off in Settings > Behaviour)
- **Lists like `dir`,** with sizes and dates, for folders and any other fence
- **Fits your screen:** follows the scaling of each monitor, with an interface size from 80% to 150% and icons from 16 to 64 pixels
- **Roll up** a fence to its title, and point at it to peek inside
- **Light:** about 0.2% of the processor with everything on, and 20 to 65 MB of memory plus 1 to 9 MB per plugin. See [the measurements](#measured)
- **Updates itself,** and tells you what changed. You can turn that off

![The settings window](docs/settings.png)

## Measured

Version 0.5.0-rc.2 with all five plugins on, tested the same way on two computers on 21 December 2026:

| | Desktop PC | Laptop, on battery |
|---|---|---|
| Processor | AMD Ryzen 5 9600X, 6 cores, 12 threads | AMD Ryzen 5 PRO 5675U, 6 cores, 12 threads |
| Graphics | AMD Radeon RX 7900 XT and Radeon Graphics | AMD Radeon Graphics |
| Memory | 32 GB DDR5-6400 | 16 GB |
| Screens | 3440x1440 and 1920x1280 | 1920x1200 (ThinkPad L13) |
| File names in the search | 2.1 million on three drives | 357 thousand |

| | Desktop PC | Laptop |
|---|---|---|
| Processor use, animated wallpaper in view | 0.24% | 0.22% |
| Processor use, windows in front | 0.11% (one screen still in view) | 0.06% |
| Memory of DUCKDOCK after the start | 39 MB | 19 MB |
| Memory of DUCKDOCK in longer use | 64 MB after 75 minutes | 18 MB, time not noted |
| Memory of the five plugins together | 19 MB | 12 MB |
| From start to the first fence | 0.06 s | 0.11 s |
| Processor time in the first 10 seconds | 0.28 s | 0.32 s |
| Reading all file names again, once a day | 9 s (33 s the first time) | 9 s |

Processor use is the share of the whole processor, plugins included. While it reads file names, the search needs up to 165 MB on the PC and 31 MB on the laptop. The starts were restarts of the program, not of the computer.

Time to find files by name, in milliseconds:

| Search | Desktop PC | Windows index there | Laptop | Windows index there |
|---|---|---|---|---|
| `logo` | 1.1 | 112 | 1.6 | 31 |
| `faktura` | 0.9 | 104 | 1.3 | 28 |
| `setup exe` | 2.1 | 198 | 1.6 | 32 |
| `e` | 5.8 | 1372 | 3.5 | 266 |

Both look anywhere in the name. The Windows index knew far fewer files: 199 thousand on the PC and 16 thousand on the laptop. For the start of a word it is faster, 6 to 78 ms on the PC and 12 to 54 ms on the laptop. All numbers are medians: 3 rounds for processor use, starts and reading, 5 runs of 15 for the search, 7 for the Windows index.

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

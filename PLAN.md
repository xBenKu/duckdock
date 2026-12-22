# DUCKDOCK plan

A desktop organizer for Windows 11, written from scratch, in the spirit of Stardock Fences and iTop Easy Desktop. Its look follows [beats.kawaikawa.com](https://beats.kawaikawa.com).

## What it does

**Version 1**
- Fences: draw one on empty desktop, then move, resize, rename, snap, roll up, or remove it.
- Tabs: several groups in one fence.
- Icons or a list in the style of `dir`, per tab.
- Folder portals: a fence that shows a real folder.
- Double-click the desktop to hide or show everything.
- Rules that sort new desktop items into fences.
- Layouts: saved automatically, restorable, separate for each monitor setup.
- Snapping, each with its own switch: to other fences and screen edges, to the size of another fence, to a grid.
  A line shows what a fence is snapping to. Fences resize from every edge and corner.
- Groups: every fence is in one, "Default" at first. A group has its own colour and can fade or disappear while not pointed at.
- Files can be dragged between fences, portals, Explorer and other programs.
- Plugins: extras that stay outside the main program.
- Icon styles: original, pixel, phosphor. Accent: green, amber, ice, pink, black and white.
- Wallpaper on every monitor: animated, still, or off. Two pictures: the plain sky with a small DUCKDOCK logo, or the duck on a pond. The sky drifts and the water ripples; the duck stays in place and breathes, blinks and flicks its tail. The sky is the dither of the KAWAIKAWA terminal wallpaper on true black, with scanlines. The picture shifts by one dot a minute against OLED burn-in. It pauses on a monitor that is covered by a full-screen window.

- Updates itself from GitHub releases, with a note on the desktop. Can be turned off.

**Later:** search across fences, a hotkey that lifts fences above open windows, Polish interface, an installer.

**Not planned:** iTop import, ads, accounts. Widgets belong in plugins.

## Two rules that must not break

1. **DUCKDOCK never moves your files.** A fence stores a list of references. Only an explicit action, such as dropping a file into a folder portal, touches the disk.
2. **The normal desktop always comes back.** Windows icons reappear on exit, on crash (a small helper process watches for it), and on uninstall.

## How it is built

| Part | Choice | Why |
|---|---|---|
| Language | Rust with `windows-rs` | One small program with no runtime to install. |
| Drawing | Own pixel code, `fontdue` for text | Simpler than Direct2D for this look, and testable without a screen. |
| Windows | One native window per fence | The rest of the desktop stays clickable. |
| Files | Windows shell APIs | Real right-click menus, drag and drop, and icons. |
| Storage | One JSON file in `%APPDATA%\DUCKDOCK`, plus snapshots | Readable, easy to back up. |

Electron and Tauri were rejected: a browser engine running all day is too heavy for a desktop, and shell drag and drop would need native code anyway.

    src/
      model.rs      fences, tabs, rules, saving (unit tested)
      view.rs       how a fence looks and what is under the mouse (unit tested)
      canvas.rs     drawing, text, pixel and phosphor icons (unit tested)
      pond.rs       the wallpaper picture (unit tested)
      wallpaper.rs  puts the pond behind the icons, one window per monitor
      shell.rs      Explorer: desktop window, items, icons, right-click menus
      app.rs        fence windows, mouse, keyboard, tray
      app/panel.rs  the settings window
      app/dnd.rs    drag and drop
      app/update.rs update notes on the desktop
      updater.rs    finds, downloads, checks and swaps in new versions (unit tested)
      settings.rs   what the settings look like (unit tested)
      plugins.rs    finds, starts and stops plugins (unit tested)
      icons.rs      icons saved between starts (unit tested)
      main.rs       start, quit, and the guard process
    plugins/        the plugins that come with it, and the guide to writing more
    tools/          package.py builds everything and the ZIP
    tests/live.py   drives a debug build on the real desktop, next to the normal one

Settings are in `%APPDATA%\DUCKDOCK\state.json`.

If the project lives in a synced folder, put the build output elsewhere with a `target-dir` in your own `.cargo/config.toml`, or the sync will copy gigabytes of temporary files.

## Learned while testing

- Other desktop organizers, such as iTop Easy Desktop, put a window of their own inside the desktop that covers fences. Run one at a time.
- Animated wallpapers such as Wallpaper Engine live in the layer behind the icons. DUCKDOCK's fences and wallpaper sit above them.
- Tested on a 3440×1440 monitor with a second one at different scaling.

## Steps

Each step ends with something you can run. Status on 20 December 2026:

| # | Build | Status |
|---|---|---|
| 0 | **Risk test** on the real desktop | Works on both monitors, above Wallpaper Engine. Win+D and an Explorer restart still need a check by hand |
| 1 | **Real icons**, opening, right-click menu, hide and restore Windows icons | Built. Icons come back after quitting and after a forced kill. Opening and right-click need a check by hand |
| 2 | **Fences.** Draw, move, snap, resize, roll up, tabs, saving | Done |
| 3 | **Drag and drop** | Done between fences and portals. To and from Explorer and apps: built, needs a check by hand |
| 4 | **The look** and the animated pond | Done |
| 5 | **Sorting** | First-run sorting, rules and folder portals: done. First-run window: not started |
| 6 | **Layouts and settings** | Tray menu and settings window: done. Snapshots and layouts per monitor setup: not started |
| 7 | **Daily use** | Start with Windows: done, with a task at sign-in (the startup list ran it 44 s after Explorer). Installer: not started |
| + | **Plugins** | Done: own process per plugin, off until turned on. Included in `plugins/`: clock, telemetry, disks, weather, search |

Step 0 comes first because it is the only part that could change the design. Windows does not officially support windows that live on the desktop, and its internals change between versions.

## Portals

Double-clicking a folder opens it inside the portal. The `..` row, or the back button of the mouse, goes up, but never above the folder chosen for the portal. After a restart a portal shows its own folder again.

Portals only show a folder. Dropping a file on a portal, on a folder inside it, or from a portal onto an ordinary fence (which means the desktop) moves or copies the real file. Windows itself does that work, so it behaves like Explorer: move on the same drive, copy to another one, Ctrl and Shift to choose, questions about conflicts, and undo in Explorer. DUCKDOCK never deletes a file. A folder that cannot be reached keeps showing its last contents.

## Plugins

A plugin is a separate program that prints rows as JSON and reads clicks. This keeps extras out of the main program, allows any language, and means a broken plugin cannot freeze the desktop. Guide: `plugins/README.md`.

## Search

`plugins/search` is a small Rust program with its own list of every file name on the built-in disks: 2.1 million names. The list stays in a file that Windows maps into memory, so it takes about 3 MB of its own; names that are new since the last reading are kept in memory. While you search, Windows lends up to 90 MB for the file and gets it back 30 s later. It reads the disks once, three minutes after the start (13 s with two threads, about 165 MB meanwhile, while the saved list already answers), then follows changes as Windows reports them. Measured on the test PC (12 threads, 2.1 million files), median times:

| Search | DUCKDOCK | Windows index, start of a word | Windows index, anywhere in the name |
|---|---|---|---|
| logo | 1.5 ms | 9 ms | 159 ms |
| faktura | 1.2 ms, 37 found | 7 ms, 4 found | 146 ms, 4 found |
| setup exe | 3.1 ms | 13 ms | 276 ms |
| e | 6.9 ms | 122 ms | 2.0 s |

It searches names only, not the text inside files. Build: `cd plugins/search`, `cargo build --release`, copy `search.exe` next to its `plugin.json`.

## Speed

Measured with four plugins on; the wallpaper is identical dot for dot, which a test checks.

| | Before | After |
|---|---|---|
| Processor time at start | 1.6 s | 0.4 s (first start 1.3 s) |
| Memory | 65 MB | 34 MB |
| Drawing one wallpaper frame | 1.46 ms | 0.91 ms |

What each plugin costs, measured on its own (processor use is of one core):

| Plugin | Processor | Memory | At start |
|---|---|---|---|
| clock | 0.01% | 1.1 MB (was 8 MB in Python) | |
| disks | under 0.01% | 1.3 MB (was 8 MB) | |
| weather | 0.02% | 1.5 MB (was 13 MB) | |
| telemetry | 0.1 to 0.2% | 9 MB (was 17 MB) | |
| search | 0.1%, about 2 to 5 ms per letter typed | 3 MB (was 117 MB) | nothing for 3 minutes, then 24 s of processor time over 13 s |

DUCKDOCK itself does no measurable extra work for them. Settings → Plugins shows live numbers.

What changed: only rows of the wallpaper that changed are sent to the screen, icons are saved for three days in `icons.bin`, the spare font is read only when a character needs it, and the wallpaper stops while the PC is locked and on monitors that windows cover completely. The mouse hook exists only while the desktop or DUCKDOCK is in front.

## Risks

| Risk | Answer |
|---|---|
| A Windows update changes the desktop internals | All of that code lives in `shell`; if it cannot attach, fall back to ordinary windows kept at the bottom |
| Slow shell extensions freeze right-click menus | Run them off the drawing thread |
| Different scaling on each monitor | Store positions per monitor; test on both from step 0 |
| Network folders go offline | Load in the background, show the last known contents |

## The look

Taken from the live site:

- Colours: background `#070c0a`, panel `#0b160f`, line `#3a714e`, green `#9dfcaf`, text `#c0d8c8`, muted `#82a58e`, warning `#e8d27a`.
- VT323 everywhere (open font licence, can be bundled).
- 1px dashed borders. A solid border means "drop here".
- Pixel icons use the same 4×4 dither as the beats covers, at 24×24 colour pixels. Pointing at an icon shows the original.
- A fence title starts with `/`. A folder portal shows its real path.
- No decorative status text: a desktop is looked at all day.

## To decide

- Interface language: English only for now. Polish can be added at any time.


## FEEDBACK

* [done] Pink theme
* [done] auto windows start as default
* [done] autosorting on start is cool - think about more programs auto sorted at start some kind of list of most popular programs games and things out there as json only used at first start
* 
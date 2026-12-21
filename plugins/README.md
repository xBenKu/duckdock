# DUCKDOCK plugins

A plugin is a small separate program in any language. DUCKDOCK starts it, shows the rows it prints in a fence, and tells it when a row is clicked. Nothing here is part of the main program, and a plugin that crashes cannot take the desktop down.

Included, as small programs that need nothing else installed: `clock`, `telemetry` (processor, memory, graphics, network), `weather` (sends the city you choose to open-meteo.com), `disks` and `search` (finds files by name). Their source is in `native/` and `search/`; `python tools/package.py` builds them.

A plugin of your own can be written in any language, Python included.

## Install

1. Open Settings → Plugins → **Open plugins folder** (`%APPDATA%\DUCKDOCK\plugins`). Plugins in a `plugins` folder next to `duckdock.exe` are found too, and those win when both have one of the same name.
2. Copy the plugin's folder there.
3. Press **Reload**, then turn the plugin on.

Plugins run with your full user rights, like any other program. Turn on only the ones you trust. New plugins are always off.

## Make one

A folder with a `plugin.json`:

```json
{
  "name": "Disks",
  "description": "Free space on every drive.",
  "run": ["python", "main.py"]
}
```

`run` is started inside the plugin's folder, without a console window. An optional `"size": [400, 250]` sets the first size of its fence. An optional `"cost": "light: about 8 MB"` tells people what to expect before they turn it on; while a plugin runs, Settings shows what it really uses.

**Show something:** print one line of JSON and flush. Each message replaces all rows.

```json
{"rows": [{"text": "C:", "right": "120 GB free", "bar": 0.7, "color": "warn", "id": "c"}]}
```

| Field | Meaning |
|---|---|
| `text` | left side |
| `right` | right side, muted |
| `bar` | 0 to 1, draws a bar under the text |
| `meter` | 0 to 1, draws `[####....]` between `text` and `right` |
| `fill` | repeated between `text` and `right`, for example `.` or `-` |
| `big` | `true` for large digits, such as a clock. In a big fence, digits, `:` and AM/PM turn into ASCII art |
| `digits` | what `big` digits are made of: nothing for `#`, `self` (each digit from itself), `solid`, or `dots` for a dot matrix |
| `tight` | `true` for less space between lines, for pictures made of characters |
| `color` | `accent`, `muted`, `warn`, or nothing |
| `right_color` | the same for `right`, and makes it as large as the text |
| `id` | makes the row clickable |
| `input` | makes the row a text box; the value is the hint shown while it is empty |
| `path` | a file or folder: the row gets its icon, opens like any item, can be dragged out, and has the Windows right-click menu. End a folder with `\` |

`meter`, `fill` and `big` stretch with the fence by themselves, so a plugin never needs to know how large it is.

Everything is optional. At most 200 rows are shown.

**React to clicks:** read lines from standard input.

```json
{"event": "click", "id": "c"}
```

With a text box, every change of its text arrives too:

```json
{"event": "input", "text": "hello"}
```

The arrow keys and Enter choose and open rows that have a `path`. DUCKDOCK does that by itself.

Stop when standard input closes. DUCKDOCK also ends plugins itself when it quits or crashes.

Error output goes to `%APPDATA%\DUCKDOCK\logs\<plugin>.log`.

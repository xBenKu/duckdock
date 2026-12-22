# Changelog

## 0.5.0 – 2026-12-22

- Starts together with the desktop when you sign in, instead of waiting behind all other startup programs
- Fences and icons appear before anything else is loaded
- Lists look like `dir`: size, date and totals, for as much as fits
- Interface size from 80% to 150%, on top of the scaling of each monitor
- Icon sizes of 16 and 24
- Telemetry shows what DUCKDOCK and its plugins use
- The duck in the tray comes back after Explorer restarts
- Search needs about 3 MB of memory instead of 117: the list of names stays in a file, and Windows reads what is needed
- Search reads the disks three minutes after the start, not while Windows is still starting. The saved list answers until then
- The mouse is only watched while the desktop is in use, not in games and other programs
- The wallpaper stops on every monitor that is fully covered, also by several windows together
- Memory no longer grows with every new icon the search shows: a small helper gets icons from Windows and ends after 3 seconds
- An icon no longer stays selected after you start it or click somewhere else
- Drawing new fences on the desktop can be turned off. The green rectangle stays
- A big rectangle drawn on the desktop keeps up with a fast mouse

## 0.4.0 – 2026-12-21

- Pink look
- Two more wallpapers: a small logo at the bottom left, and a clean one without anything
- Six clock styles: click the clock to change it
- Settings open with a click on the duck in the tray, or by starting DUCKDOCK again
- Update and restart straight from Settings
- The update note looks for a free place instead of covering a fence
- Plugin costs show the share of the whole processor, not of one core
- New installs start with Windows, and a welcome note lets you turn that off
- The first start sorts about 500 popular games and programs by name, with new tabs for web, chat, dev and art
- Moving the program's folder no longer breaks starting with Windows

## 0.3.1 – 2026-12-20

- Ready for a public repository: a licence, a screenshot, and a form for bug reports
- The programs no longer contain folder names of the computer that built them

## 0.3.0 – 2026-12-20

- Plugins no longer need Python: clock, weather, disks and telemetry are small programs now
- One ZIP to send: unzip anywhere and start, plugins included
- Updates reach the plugin programs too
- Plugins use up to nine times less memory
- Plugins next to duckdock.exe are found, ahead of old ones in the settings folder

## 0.2.0 – 2026-12-20

- Updates itself from GitHub, with a note on the desktop and a summary of changes
- Portals open folders inside the fence, with `..` to go back
- File search plugin, many times faster than Windows search
- Groups with their own colour, fading and fade level
- Resize fences from every edge, with snapping to edges, sizes and a grid
- Starts four times lighter: icons are kept between starts
- Plugins show what they cost in processor time and memory
- Clicking outside a fence ends typing in search and fence names
- Clock, telemetry, disks and weather plugins that stretch with their fence

## 0.1.0 – 2026-12-20

- First version: fences, drag and drop, the pond wallpaper, settings and plugins

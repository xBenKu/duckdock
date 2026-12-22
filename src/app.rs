//! Fence windows, mouse and keyboard, tray icon.
use crate::canvas::{Canvas, Fonts, Img, Rect, Rgb, phosphor, pixelate};
use crate::{autostart, icons};
use crate::model::*;
use crate::shell::{self, Desktop, Screen};
use crate::settings::Step;
use crate::plugins::{self, Host, Manifest, News};
use crate::view::{self, Hit, Label, Look, Metrics};
use crate::wallpaper;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

mod dnd;
mod panel;
mod update;

/// Debug builds use other names, so they can run next to the real one.
const DEV: bool = cfg!(debug_assertions);
pub const MAIN_CLASS: PCWSTR = if DEV { w!("DuckdockMainDev") } else { w!("DuckdockMain") };
pub const ONLY_ONE: PCWSTR = if DEV { w!("Local\\DUCKDOCKDev") } else { w!("Local\\DUCKDOCK") };
const FENCE_CLASS: PCWSTR = if DEV { w!("DuckdockFenceDev") } else { w!("DuckdockFence") };
const WM_FOLDER: u32 = WM_APP + 4;
const WM_PLUGIN: u32 = WM_APP + 5;
/// From the mouse hook: a button went down somewhere. lparam = the point.
const WM_CLICK: u32 = WM_APP + 6;
const WM_UPDATE: u32 = WM_APP + 7;
/// Open the settings window, also from a second start of the program.
pub const WM_SETTINGS: u32 = WM_APP + 8;
const WM_ICON: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// From the mouse hook: 0 = double-click, 1 = drag, 2 = drag ended, and see DRAG_ON and DRAG_LOST. lparam = start and end points.
const WM_DESK: u32 = WM_APP + 3;

struct Icons {
    original: Img,
    styled: Img,
    /// The same for groups with their own colour. Only phosphor icons need it.
    tinted: HashMap<Rgb, Img>,
}
struct Win {
    id: u32,
    hwnd: HWND,
    look: Look,
    /// Screen rectangle of the open fence, kept inside the monitors.
    r: (i32, i32, i32, i32),
    scale: f32,
    /// The last picture, kept so fading does not have to draw it again.
    canvas: Option<Canvas>,
    /// 0 to 1.
    seen: f32,
    left: Instant,
}
enum Drag {
    Press { id: u32, hit: Hit, at: POINT },
    Move { id: u32, from: POINT, start: (i32, i32), onto: Option<u32> },
    Size { id: u32, from: POINT, start: (i32, i32, i32, i32), side: (i8, i8) },
}
struct App {
    st: State,
    file: PathBuf,
    items: HashMap<String, Item>,
    icons: HashMap<String, Icons>,
    /// Icons already requested, so a missing one is not asked for again and again.
    asked: HashSet<String>,
    /// What each portal's folder holds, and the same items by path.
    folders: HashMap<String, Vec<Item>>,
    extra: HashMap<String, Item>,
    folders_due: usize,
    ticks: u32,
    want_folders: Sender<String>,
    got_folders: Receiver<(String, Option<Vec<Item>>)>,
    host: Host,
    plugins: Vec<Manifest>,
    problems: Vec<String>,
    news: Receiver<(String, u32, News)>,
    panel: Option<panel::Panel>,
    seen: Option<Vec<(std::ffi::OsString, u64)>>,
    fonts: Fonts,
    wins: Vec<Win>,
    desk: Option<Desktop>,
    screens: Vec<Screen>,
    main: HWND,
    ghost: Option<HWND>,
    band: Option<shell::Band>,
    /// Lines to whatever a fence is snapping to.
    lines: Vec<HWND>,
    expected: Option<dnd::Expect>,
    /// Timer ticks left during which folders are checked more often.
    hurry: u32,
    updates: Sender<update::Ask>,
    found: Receiver<update::Found>,
    /// Shown in Settings.
    update_status: String,
    update_step: Step,
    /// Asked for in Settings: restart as soon as the download is done.
    restart_when_ready: bool,
    /// The version offered in the note, to skip it.
    pending: Option<String>,
    /// The window in front when typing began.
    front: Option<isize>,
    drag: Option<Drag>,
    hidden: bool,
    /// Name to store it under, where to get it, and its size.
    want_icons: Sender<(String, String, i32)>,
    got_icons: Receiver<(String, Img)>,
    pond: Sender<wallpaper::Settings>,
}
thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Runs `f` on the app. Does nothing if a nested window message arrives while it is in use.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}
/// Debug builds can be driven by tests/live.py without touching the real mouse.
#[cfg(debug_assertions)]
static FAKE: AtomicIsize = AtomicIsize::new(-1);
/// Take the keyboard, except during a test: the user may be typing somewhere else.
fn focus(top: HWND, window: HWND) {
    #[cfg(debug_assertions)]
    if FAKE.load(Relaxed) != -1 {
        return;
    }
    unsafe {
        let _ = SetForegroundWindow(top);
        let _ = SetFocus(Some(window));
    }
}
/// During a test the user's own mouse and keys must not join in: theirs are posted, the test's are sent.
#[cfg(debug_assertions)]
fn real_input(msg: u32) -> bool {
    let input = (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg) || (WM_KEYFIRST..=WM_KEYLAST).contains(&msg);
    FAKE.load(Relaxed) != -1 && input && unsafe { !InSendMessage().as_bool() }
}
fn cursor() -> POINT {
    #[cfg(debug_assertions)]
    if FAKE.load(Relaxed) != -1 {
        let v = FAKE.load(Relaxed);
        return POINT { x: v as i16 as i32, y: (v >> 16) as i16 as i32 };
    }
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}
fn inside((x, y, w, h): (i32, i32, i32, i32), p: POINT) -> bool {
    Rect::new(x, y, w, h).has(p.x, p.y)
}

/// Rows of a plugin share one icon per kind of file, because results change with every key.
/// Programs and shortcuts have their own.
fn icon_key(path: &str) -> String {
    if path.ends_with('\\') || path.ends_with(UP) {
        return "*\\".into();
    }
    let ext = std::path::Path::new(path).extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if ["exe", "lnk", "url", "ico", "scr", "appref-ms"].contains(&ext.as_str()) { path.into() } else { format!("*.{ext}") }
}

/* ---------- state and windows ---------- */
impl App {
    fn save(&self) {
        if let Err(e) = self.st.save(&self.file) {
            eprintln!("could not save {}: {e}", self.file.display());
        }
    }
    fn screen_at(&self, x: i32, y: i32) -> Screen {
        let hit = self.screens.iter().find(|s| inside(s.full, POINT { x, y }));
        *hit.or_else(|| self.screens.iter().find(|s| s.primary)).unwrap_or(&self.screens[0])
    }
    /// Dots across an icon. Small ones would turn to mush with fewer than they have pixels.
    fn dots(&self) -> usize {
        let n = self.st.icon_size as usize;
        if n <= 24 { n } else { n / 2 }
    }
    /// The monitors, with the size chosen in Settings on top of their own scaling.
    fn read_screens(ui: u32) -> Vec<Screen> {
        shell::screens().into_iter().map(|s| Screen { scale: s.scale * ui as f32 / 100., ..s }).collect()
    }
    fn style(&self, img: &Img) -> Img {
        match self.st.style {
            IconStyle::Original => img.clone(),
            // Two screen pixels per icon pixel at 100% scaling.
            IconStyle::Pixel => pixelate(img, self.dots()),
            IconStyle::Phosphor => phosphor(img, self.dots(), &self.st.accent.theme().ramp),
        }
    }
    fn rescan(&mut self) {
        let placed = self.st.fences.iter().flat_map(|f| &f.tabs).flat_map(|t| &t.items).map(String::as_str).collect();
        let Some(items) = shell::scan(&placed) else { return };
        self.seen = shell::fingerprint();
        if self.settle(&items) {
            self.save();
        }
        if self.st.fences.is_empty() {
            let s = self.screens.iter().find(|s| s.primary).unwrap_or(&self.screens[0]);
            self.st.first_layout(&items, s.work, s.scale);
            self.save();
        } else if self.st.reconcile(&items) {
            self.save();
        }
        self.items = items.into_iter().map(|i| (i.path.clone(), i)).collect();
        self.ask_icons();
        self.sync();
    }
    fn ask_icons(&mut self) {
        let (items, extra) = (&self.items, &self.extra);
        let rows = self.st.fences.iter().flat_map(|f| &f.tabs).flat_map(|t| &t.rows).filter_map(|r| r.path.clone());
        let rows: HashMap<String, String> = rows.map(|p| (icon_key(&p), p)).collect();
        let known = |p: &String| p.starts_with('*') || items.contains_key(p) || extra.contains_key(p) || rows.contains_key(p);
        self.icons.retain(|p, _| known(p));
        self.asked.retain(known);
        let n = (self.st.icon_size as f32 * self.screens.iter().map(|s| s.scale).fold(1., f32::max)).round() as i32;
        let ups: HashMap<String, String> = self.extra.keys().filter(|p| p.ends_with(UP)).map(|p| (icon_key(p), p.clone())).collect();
        let own = self.items.keys().chain(self.extra.keys().filter(|p| !p.ends_with(UP))).map(|p| (p, p)).chain(&ups);
        for (key, path) in own.chain(rows.iter()) {
            if self.asked.insert(key.clone()) {
                let path = path.strip_suffix(UP).unwrap_or(path).trim_end_matches('\\');
                let _ = self.want_icons.send((key.clone(), path.to_string(), n));
            }
        }
    }
    fn metrics(&self, s: f32) -> Metrics {
        Metrics { s, icon: self.st.icon_size as f32, alpha: self.st.opacity * 255 / 100 }
    }

    /* ---------- portals ---------- */
    /// Reading happens on another thread: network folders can take a long time.
    fn poll_folders(&mut self) {
        if self.folders_due == 0 {
            let all = self.st.open_dirs();
            self.folders_due = all.len();
            all.into_iter().for_each(|d| {
                let _ = self.want_folders.send(d);
            });
        }
    }
    fn folder_news(&mut self) {
        while let Ok((dir, items)) = self.got_folders.try_recv() {
            self.folders_due = self.folders_due.saturating_sub(1);
            let lost = items.is_none();
            let note = if lost { "Can't reach this folder right now." } else { "" };
            // An unreachable folder keeps showing what it held before.
            let items = items.or_else(|| self.folders.get(&dir).cloned()).unwrap_or_default();
            let same = self.folders.get(&dir) == Some(&items);
            let mut stale = !same;
            for t in self.st.tabs_mut().filter(|t| t.dir() == Some(&dir)) {
                let up = t.at.as_ref().map(|d| format!("{d}{UP}"));
                let paths: Vec<String> = up.into_iter().chain(items.iter().map(|i| i.path.clone())).collect();
                if t.note != note || t.items != paths {
                    (t.note, t.items, stale) = (note.into(), paths, true);
                }
            }
            if stale {
                self.folders.insert(dir, items);
                // Folders above the open ones are kept, so that going up shows them at once.
                let open = self.st.open_dirs();
                self.folders.retain(|d, _| open.iter().any(|o| o.starts_with(d.as_str())));
                let ups = open.iter().map(|d| Item { path: format!("{d}{UP}"), name: "..".into(), ..Default::default() });
                self.extra = self.folders.values().flatten().cloned().chain(ups).map(|i| (i.path.clone(), i)).collect();
                self.ask_icons();
                self.paint_all();
            }
        }
    }
    /// Opens a folder of a portal inside it, or goes up. Returns anything else, to be opened by Windows.
    fn browse(&mut self, id: u32, path: String) -> Option<String> {
        let folder = self.extra.get(&path).is_some_and(|i| i.ext == "folder");
        let t = self.st.fence(id)?.tab_mut();
        if t.folder.is_none() {
            return Some(path);
        }
        let mut select = None;
        if path.ends_with(UP) {
            select = Some(t.up()?);
        } else if !folder || !t.enter(&path) {
            return Some(path);
        }
        let dir = t.dir()?.to_string();
        let known = self.folders.get(&dir).cloned();
        let up = self.st.fence(id)?.tab().at.as_ref().map(|d| format!("{d}{UP}"));
        if let Some(u) = &up {
            self.extra.insert(u.clone(), Item { path: u.clone(), name: "..".into(), ..Default::default() });
        }
        let t = self.st.fence(id)?.tab_mut();
        t.note = if known.is_some() { "" } else { "Reading the folder…" }.into();
        t.items = up.into_iter().chain(known.into_iter().flatten().map(|i| i.path)).collect();
        if let Some(w) = self.win(id) {
            (w.look.scroll, w.look.hot, w.look.sel) = (0, None, select.clone());
        }
        // Back where you came from: that folder is selected and in view.
        if let Some(k) = select.and_then(|s| self.st.fence(id)?.tab().items.iter().position(|i| *i == s)) {
            self.reveal(id, k);
        }
        self.ask_icons();
        self.paint(id);
        self.folders_due += 1;
        let _ = self.want_folders.send(dir);
        None
    }
    /// Scroll just enough to show a row.
    fn reveal(&mut self, id: u32, row: usize) {
        let Some(k) = self.wins.iter().position(|w| w.id == id) else { return };
        let Some(f) = self.st.fences.iter().find(|f| f.id == id) else { return };
        let m = self.metrics(self.wins[k].scale);
        let win = &mut self.wins[k];
        let l = view::layout(f, win.r.2, win.r.3, win.look.scroll, m, &mut self.fonts);
        if let Some(r) = l.cells.get(row) {
            win.look.scroll += (r.y + r.h - (l.body.y + l.body.h)).max(0) - (l.body.y - r.y).max(0);
        }
    }
    fn add_portal(&mut self, dir: String, into: Option<u32>) {
        if self.st.portals().any(|(_, d)| d == dir) {
            return;
        }
        let tab = Tab { list: true, note: "Reading the folder…".into(), folder: Some(dir.clone()), ..Tab::new(&short_path(&dir)) };
        match into.and_then(|id| self.st.fence(id)) {
            Some(f) => {
                f.tabs.push(tab);
                f.cur = f.tabs.len() - 1;
                f.rolled = false;
            }
            None => self.place(tab, (400, 250)),
        }
        self.save();
        self.sync();
        self.folders_due += 1;
        let _ = self.want_folders.send(dir);
    }
    fn place(&mut self, tab: Tab, size: (u16, u16)) {
        let s = *self.screens.iter().find(|s| s.primary).unwrap_or(&self.screens[0]);
        let size = (view::px(size.0.clamp(150, 2000) as f32, s.scale), view::px(size.1.clamp(70, 2000) as f32, s.scale));
        let id = self.st.place(tab, s.work, size);
        if self.st.grid {
            let step = view::px(self.st.grid_size as f32, s.scale);
            if let Some(f) = self.st.fence(id) {
                (f.x, f.y) = (to_grid(f.x, s.work.0, step), to_grid(f.y, s.work.1, step));
            }
        }
    }

    /* ---------- plugins ---------- */
    /// Where plugins are looked for: next to the program first, then in the settings folder.
    fn plugin_dirs(&self) -> Vec<PathBuf> {
        let here = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("plugins")));
        here.into_iter().chain([self.plugin_dir()]).collect()
    }
    fn plugin_dir(&self) -> PathBuf {
        self.file.with_file_name("plugins")
    }
    /// Look for plugins again and start the ones that are turned on.
    fn load_plugins(&mut self) {
        (self.plugins, self.problems) = plugins::discover(&self.plugin_dirs());
        for id in self.st.plugins.clone() {
            self.start_plugin(&id);
        }
        self.sync();
    }
    fn start_plugin(&mut self, id: &str) {
        let found = self.plugins.iter().find(|m| m.id == id).cloned();
        if !self.st.tabs_mut().any(|t| t.plugin.as_deref() == Some(id)) {
            let Some(m) = &found else { return };
            self.place(Tab { plugin: Some(id.into()), ..Tab::new(&m.name.to_lowercase()) }, m.size.unwrap_or((400, 250)));
            self.save();
        }
        let note = match found.map(|m| self.host.start(&m)) {
            None => "This plugin is not in the plugins folder.".to_string(),
            Some(Err(e)) => format!("Could not start: {e}"),
            Some(Ok(())) => String::new(),
        };
        self.plugin_tab(id, vec![], &note);
    }
    fn toggle_plugin(&mut self, id: &str) {
        if self.st.plugins.iter().any(|p| p == id) {
            self.host.stop(id);
            self.st.plugins.retain(|p| p != id);
            self.st.drop_tabs(|t| t.plugin.as_deref() == Some(id));
        } else {
            self.st.plugins.push(id.into());
            self.start_plugin(id);
        }
        self.save();
        self.sync();
    }
    fn plugin_tab(&mut self, id: &str, rows: Vec<plugins::Row>, note: &str) {
        let mut paint = vec![];
        for f in &mut self.st.fences {
            for (k, t) in f.tabs.iter_mut().enumerate().filter(|(_, t)| t.plugin.as_deref() == Some(id)) {
                if t.rows != rows || t.note != note {
                    (t.rows, t.note) = (rows.clone(), note.into());
                    if k == f.cur {
                        paint.push(f.id);
                    }
                }
            }
        }
        if !paint.is_empty() && rows.iter().any(|r| r.path.is_some()) {
            self.ask_icons();
        }
        paint.into_iter().for_each(|i| self.paint(i));
    }
    fn plugin_news(&mut self) {
        let mut ended = false;
        while let Ok((id, serial, n)) = self.news.try_recv() {
            if !self.host.is_current(&id, serial) {
                continue;
            }
            match n {
                News::Rows(r) => self.plugin_tab(&id, r, "Nothing to show."),
                News::Ended => {
                    self.host.stop(&id);
                    self.plugin_tab(&id, vec![], "The plugin stopped. Reload it in Settings.");
                    ended = true;
                }
            }
        }
        if ended {
            self.panel_paint();
        }
    }
    /// Make windows match the fences.
    fn sync(&mut self) {
        let ids: Vec<u32> = self.st.fences.iter().map(|f| f.id).collect();
        self.wins.retain(|w| {
            let keep = ids.contains(&w.id) && unsafe { IsWindow(Some(w.hwnd)).as_bool() };
            if !keep {
                close(w.hwnd);
            }
            keep
        });
        let Some(d) = self.desk else { return };
        for id in ids {
            if !self.wins.iter().any(|w| w.id == id)
                && let Some(hwnd) = child(d)
            {
                dnd::register(hwnd);
                self.wins.push(Win { id, hwnd, look: Look::default(), r: (0, 0, 0, 0), scale: 1., canvas: None, seen: 1., left: Instant::now() });
            }
            self.paint(id);
        }
    }
    fn rebuild(&mut self) {
        self.wins.drain(..).for_each(|w| close(w.hwnd));
        self.lines.drain(..).for_each(close);
        self.drag = None;
        self.band_off();
        self.screens = Self::read_screens(self.st.ui_size);
        self.desk = Desktop::find();
        self.native_icons();
        if !self.screens.is_empty() {
            self.sync();
        }
    }
    /// At sign-in DUCKDOCK can be there before Explorer. Looking for a window costs next to nothing.
    fn wait_for_desktop(&self) {
        unsafe {
            SetTimer(Some(self.main), DESKTOP_TIMER, 50, None);
        }
    }
    fn native_icons(&self) {
        if let Some(d) = self.desk {
            d.show_icons(shell::user_wants_icons() && !self.st.replace_icons);
        }
    }
    fn win(&mut self, id: u32) -> Option<&mut Win> {
        self.wins.iter_mut().find(|w| w.id == id)
    }
    fn paint(&mut self, id: u32) {
        let (Some(k), Some(d)) = (self.wins.iter().position(|w| w.id == id), self.desk) else { return };
        let Some(f) = self.st.fences.iter().find(|f| f.id == id) else { return };
        let s = self.screen_at(f.x + f.w / 2, f.y + 8);
        // Saved positions stay untouched when a monitor is missing; only the window moves.
        let (wx, wy, ww, wh) = s.work;
        let (w, h) = (f.w.min(ww), f.h.min(wh));
        let (x, y) = (f.x.clamp(wx, wx + ww - w), f.y.clamp(wy, wy + wh - if f.rolled { view::head_h(s.scale) } else { h }));
        let theme = self.st.theme_of(f);
        let tint = self.st.group(f.group).color.filter(|_| self.st.style == IconStyle::Phosphor);
        if let Some(c) = tint {
            let n = self.dots();
            for p in &f.tab().items {
                if let Some(i) = self.icons.get_mut(p)
                    && !i.tinted.contains_key(&c)
                {
                    i.tinted.insert(c, phosphor(&i.original, n, &theme.ramp));
                }
            }
        }
        let m = self.metrics(s.scale);
        let win = &mut self.wins[k];
        win.r = (x, y, w, h);
        win.scale = s.scale;
        let shown = if f.rolled && !win.look.peek { view::head_h(s.scale) } else { h };
        let max = view::layout(f, w, shown, 0, m, &mut self.fonts).max_scroll();
        win.look.scroll = win.look.scroll.clamp(0, max);
        let (items, extra, icons) = (&self.items, &self.extra, &self.icons);
        let plugin = f.tab().plugin.is_some();
        let label = |p: &str| {
            let i = items.get(p).or_else(|| extra.get(p));
            if i.is_none() && !plugin {
                return None;
            }
            let ic = icons.get(p).or_else(|| icons.get(&icon_key(p)));
            let (name, ext, when) = i.map_or(("", "", ""), |i| (&i.name, &i.ext, &i.when));
            Some(Label { name, ext, when, size: i.and_then(|i| i.size), img: ic.map(|c| tint.and_then(|t| c.tinted.get(&t)).unwrap_or(&c.styled)), original: ic.map(|c| &c.original) })
        };
        let c = view::paint(f, (w, shown), &win.look, m, &theme, &mut self.fonts, label);
        let (lx, ly) = d.local(x, y);
        unsafe {
            let hwnd = win.hwnd;
            if win.look.peek {
                let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
            win.canvas = Some(c);
            self.show(k, Some((lx, ly)));
            // Make sure: not every Windows version moves child windows that way.
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() && (r.left, r.top, r.right - r.left, r.bottom - r.top) != (x, y, w, shown) {
                let _ = SetWindowPos(hwnd, None, lx, ly, w, shown, SWP_NOACTIVATE | SWP_NOZORDER);
            }
            let _ = ShowWindow(hwnd, if self.hidden { SW_HIDE } else { SW_SHOWNA });
        }
        self.fade(id);
    }

    /* ---------- fading ---------- */
    fn show(&self, k: usize, at: Option<(i32, i32)>) {
        let w = &self.wins[k];
        let Some(c) = &w.canvas else { return };
        if w.seen > 0. {
            shell::present(w.hwnd, c, (w.seen * 255.).round().max(1.) as u8, at);
        } else {
            // Invisible, but not quite empty: Windows sends no mouse to empty pixels.
            let ghost = Canvas { px: vec![0x0100_0000; c.px.len()], clip: c.clip, ..*c };
            shell::present(w.hwnd, &ghost, 255, at);
        }
    }
    /// How visible a fence should be now. None while waiting a moment after the mouse left.
    fn wanted(&self, k: usize) -> Option<f32> {
        let w = &self.wins[k];
        let busy = match self.drag {
            Some(Drag::Press { id, .. } | Drag::Move { id, .. } | Drag::Size { id, .. }) => id == w.id,
            None => false,
        };
        let l = &w.look;
        let note = self.st.fences.iter().any(|f| f.id == w.id && f.note);
        if note || self.panel.is_some() || busy || l.hover || l.over || l.peek || l.typing || l.rename.is_some() {
            return Some(1.);
        }
        let Some(group) = self.st.fences.iter().find(|f| f.id == w.id).map(|f| self.st.group(f.group)) else { return Some(1.) };
        let rest = match group.idle {
            Idle::Stay => return Some(1.),
            Idle::Fade => group.faded as f32 / 100.,
            Idle::Hide => 0.,
        };
        (w.left.elapsed() > Duration::from_millis(500) || w.seen <= rest).then_some(rest)
    }
    /// Start a timer if this fence is not as visible as it should be.
    fn fade(&self, id: u32) {
        if let Some(k) = self.wins.iter().position(|w| w.id == id)
            && self.wanted(k) != Some(self.wins[k].seen)
        {
            unsafe {
                SetTimer(Some(self.wins[k].hwnd), 2, 30, None);
            }
        }
    }
    fn fade_step(&mut self, id: u32) {
        let Some(k) = self.wins.iter().position(|w| w.id == id) else { return };
        let Some(to) = self.wanted(k) else { return };
        let w = &mut self.wins[k];
        let step = if to > w.seen { 0.25 } else { 0.08 };
        let next = w.seen + (to - w.seen).clamp(-step, step);
        if next != w.seen {
            w.seen = next;
            self.show(k, None);
        }
        if next == to {
            unsafe {
                let _ = KillTimer(Some(self.wins[k].hwnd), 2);
            }
        }
    }
    /// Check every fence again, for example after the settings window closed.
    fn wake(&mut self) {
        for k in 0..self.wins.len() {
            self.wins[k].left = Instant::now();
            self.fade(self.wins[k].id);
        }
    }
    fn assign(&mut self, fence: u32, group: u32) {
        if let Some(f) = self.st.fence(fence) {
            f.group = group;
            self.save();
            self.paint(fence);
            self.panel_paint();
        }
    }
    fn paint_all(&mut self) {
        for id in self.wins.iter().map(|w| w.id).collect::<Vec<_>>() {
            self.paint(id);
        }
    }
    fn hit(&mut self, id: u32, p: POINT) -> Option<Hit> {
        let w = self.wins.iter().find(|w| w.id == id)?;
        let f = self.st.fences.iter().find(|f| f.id == id)?;
        let h = if f.rolled && !w.look.peek { view::head_h(w.scale) } else { w.r.3 };
        let m = self.metrics(w.scale);
        let l = view::layout(f, w.r.2, h, w.look.scroll, m, &mut self.fonts);
        Some(l.hit(p.x - w.r.0, p.y - w.r.1, w.r.2, h, w.scale))
    }
    /// The fence under the mouse, if any. `wins` is ordered from bottom to top.
    fn fence_at(&self, p: POINT, not: u32) -> Option<u32> {
        self.wins
            .iter()
            .rev() // the one on top
            .filter(|w| w.id != not)
            .find(|w| {
                let rolled = self.st.fences.iter().any(|f| f.id == w.id && f.rolled);
                let h = if rolled && !w.look.peek { view::head_h(w.scale) } else { w.r.3 };
                inside((w.r.0, w.r.1, w.r.2, h), p)
            })
            .map(|w| w.id)
    }
    fn mark(&mut self, old: Option<u32>, new: Option<u32>) {
        if old == new {
            return;
        }
        for (id, on) in [(old, false), (new, true)] {
            if let Some(id) = id {
                if let Some(w) = self.win(id) {
                    w.look.over = on;
                }
                self.paint(id);
            }
        }
    }

    /* ---------- the rectangle of a fence being drawn ---------- */
    fn band(&mut self, x: i32, y: i32, w: i32, h: i32, s: f32, text: &str) {
        let Some(d) = self.desk else { return };
        if self.ghost.is_none() {
            self.ghost = child(d);
        }
        let Some(g) = self.ghost else { return };
        let green = self.st.accent.theme().green;
        let mut one = Canvas::new(2, 1);
        one.fill(Rect::new(0, 0, 1, 1), green, 22);
        one.fill(Rect::new(1, 0, 1, 1), green, 255);
        let (inside, edge) = (one.px[0], one.px[1]);
        if !self.band.as_ref().is_some_and(|b| b.fits(w, h, inside)) {
            // A little more than needed, so it does not have to grow at every step.
            self.band = shell::Band::new(w + 400, h + 300, inside);
        }
        let label = (!text.is_empty()).then(|| {
            let size = 18. * s;
            let mut c = Canvas::new(self.fonts.width(text, size) + 2, view::px(26., s));
            c.fill(Rect::new(0, 0, c.w, c.h), green, 22);
            c.text(&mut self.fonts, 0, 0, text, size, green);
            c
        });
        if let Some(b) = &mut self.band {
            b.show(g, d.local(x, y), (w, h), edge, view::px(1., s).max(1), label.as_ref().map(|c| (c, view::px(8., s), view::px(6., s))));
            unsafe {
                let _ = ShowWindow(g, SW_SHOWNA);
            }
        }
    }
    fn band_off(&mut self) {
        self.band = None;
        if let Some(g) = self.ghost.take() {
            unsafe {
                let _ = DestroyWindow(g);
            }
        }
    }
    /// Other fences as they appear now: a rolled-up one is only its title.
    fn shown(&self, not: u32) -> Vec<(i32, i32, i32, i32)> {
        let rolled = |id| self.st.fences.iter().any(|f| f.id == id && f.rolled);
        let h = |w: &Win| if rolled(w.id) && !w.look.peek { view::head_h(w.scale) } else { w.r.3 };
        self.wins.iter().filter(|w| w.id != not).map(|w| (w.r.0, w.r.1, w.r.2, h(w))).collect()
    }
    fn show_lines(&mut self, lines: &[(i32, i32, i32, i32)]) {
        let Some(d) = self.desk else { return };
        // Kept and hidden instead of destroyed: every new window on the desktop involves Explorer.
        for h in self.lines.iter().skip(lines.len()) {
            unsafe {
                let _ = ShowWindow(*h, SW_HIDE);
            }
        }
        while self.lines.len() < lines.len() {
            let Some(h) = child(d) else { return };
            self.lines.push(h);
        }
        for (h, (x, y, w, t)) in self.lines.iter().zip(lines) {
            let mut c = Canvas::new(*w, *t);
            c.fill(Rect::new(0, 0, *w, *t), self.st.accent.theme().green, 255);
            let (lx, ly) = d.local(*x, *y);
            unsafe {
                let _ = SetWindowPos(*h, Some(HWND_TOP), lx, ly, c.w, c.h, SWP_NOACTIVATE);
                shell::present(*h, &c, 255, None);
                let _ = ShowWindow(*h, SW_SHOWNA);
            }
        }
    }

    /* ---------- mouse ---------- */
    /// Nothing stays selected, except in a fence that contains `keep`.
    fn deselect(&mut self, keep: Option<POINT>) {
        let ids: Vec<u32> = self.wins.iter_mut().filter(|w| w.look.sel.is_some() && !keep.is_some_and(|p| inside(w.r, p))).map(|w| {
            w.look.sel = None;
            w.id
        }).collect();
        for id in ids {
            self.paint(id);
        }
    }
    /// Opens it. The mark has done its job then, like in the Start menu.
    fn launch(&mut self, path: &str) {
        self.deselect(None);
        shell::open(path);
    }
    fn mouse_down(&mut self, id: u32) {
        let at = cursor();
        self.end_rename(true);
        self.stop_typing();
        let Some(hit) = self.hit(id, at) else { return };
        let sel = match hit {
            Hit::Item(i) => self.st.fence(id).and_then(|f| f.tab().items.get(i).cloned()),
            _ => None,
        };
        for k in self.wins.iter_mut().map(|w| {
            let new = if w.id == id { sel.clone() } else { None };
            let changed = w.look.sel != new;
            w.look.sel = new;
            (w.id, changed)
        }).collect::<Vec<_>>() {
            if k.1 {
                self.paint(k.0);
            }
        }
        if let Some(k) = self.wins.iter().position(|w| w.id == id) {
            let w = self.wins.remove(k);
            self.wins.push(w);
        }
        if let Some(w) = self.win(id) {
            unsafe {
                let _ = SetWindowPos(w.hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                SetCapture(w.hwnd);
            }
        }
        self.drag = Some(Drag::Press { id, hit, at });
    }
    /// Returns an item when it starts being dragged: that runs outside of the app's borrow.
    fn mouse_move(&mut self, id: u32) -> Option<String> {
        let p = cursor();
        if let Some(Drag::Press { id, hit: Hit::Item(i), at }) = self.drag
            && (p.x - at.x).abs() + (p.y - at.y).abs() > 5
        {
            self.drag = None;
            let path = self.path_at(id, i)?;
            // "… and 200 more" stands for the portal's folder itself: not something to move.
            let more = self.extra.get(&path).is_some_and(|e| e.ext.is_empty()) && self.folders.contains_key(&path);
            return (!more && !path.ends_with(UP)).then_some(path);
        }
        if let Some(d) = self.drag.take() {
            self.drag = Some(self.dragging(d, p));
            return None;
        }
        let hit = self.hit(id, p);
        let rolled = self.st.fence(id).is_some_and(|f| f.rolled);
        let w = self.win(id)?;
        let hot = if let Some(Hit::Item(i)) = hit { Some(i) } else { None };
        let entered = !w.look.hover;
        if entered || w.look.hot != hot {
            w.look.hover = true;
            w.look.hot = hot;
            let hwnd = w.hwnd;
            self.paint(id);
            if entered {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // Windows would report at once that the real mouse is elsewhere.
                #[cfg(debug_assertions)]
                if FAKE.load(Relaxed) != -1 {
                    t.cbSize = 0;
                }
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                    if rolled {
                        SetTimer(Some(hwnd), 1, 250, None);
                    }
                }
            }
        }
        None
    }
    fn dragging(&mut self, d: Drag, p: POINT) -> Drag {
        match d {
            Drag::Press { id, hit, at } if (p.x - at.x).abs() + (p.y - at.y).abs() > 5 => {
                let Some(f) = self.st.fence(id) else { return d };
                match hit {
                    Hit::Head | Hit::Tab(_) => Drag::Move { id, from: at, start: (f.x, f.y), onto: None },
                    Hit::Side(a, b) => {
                        let Some(r) = self.win(id).map(|w| w.r) else { return d };
                        Drag::Size { id, from: at, start: r, side: (a, b) }
                    }
                    _ => d,
                }
            }
            Drag::Move { id, from, start, onto } => {
                let (x, y) = (start.0 + p.x - from.x, start.1 + p.y - from.y);
                let others = self.shown(id);
                let works: Vec<_> = self.screens.iter().map(|s| s.work).collect();
                let Some(w) = self.wins.iter().find(|w| w.id == id) else { return Drag::Move { id, from, start, onto } };
                let (rw, rh, scale) = (w.r.2, w.r.3, w.scale);
                let near = if self.st.snap { snap((x, y, rw, rh), &others, &works, view::px(12., scale)) } else { (None, None) };
                // Other fences and edges win; the grid takes over where nothing is close.
                let o = self.screen_at(p.x, p.y).work;
                let step = view::px(self.st.grid_size as f32, scale);
                let grid = |v, from| if self.st.grid { to_grid(v, from, step) } else { v };
                let pos = (near.0.map_or_else(|| grid(x, o.0), |n| n.pos), near.1.map_or_else(|| grid(y, o.1), |n| n.pos));
                self.show_lines(&guides(near, (pos.0, pos.1, rw, rh), &others, view::px(2., scale)));
                if let Some(f) = self.st.fence(id) {
                    (f.x, f.y) = pos;
                }
                self.paint(id);
                // Dropping a title on another title stacks the two fences.
                let new = self.fence_at(p, id).filter(|o| self.wins.iter().any(|w| w.id == *o && p.y < w.r.1 + view::head_h(w.scale)));
                self.mark(onto, new);
                Drag::Move { id, from, start, onto: new }
            }
            Drag::Size { id, from, start, side } => {
                let s = self.win(id).map_or(1., |w| w.scale);
                let others = self.shown(id);
                let open: Vec<_> = self.wins.iter().filter(|w| w.id != id).map(|w| w.r).collect();
                let screen = self.screen_at(start.0 + start.2 / 2, start.1 + 8).work;
                let stops = Stops { others: &others, sizes: &open, screen, gap: view::px(12., s), edges: self.st.snap, same: self.st.snap_size };
                let grid = self.st.grid.then(|| view::px(self.st.grid_size as f32, s));
                let min = (view::px(150., s), view::px(124., s));
                let (new, [stop_w, stop_h]) = stops.resize(start, side, (p.x - from.x, p.y - from.y), min, grid);
                if let Some(f) = self.st.fence(id) {
                    // Leave alone what is not being dragged: it may be saved for a bigger screen.
                    if side.0 != 0 {
                        (f.x, f.w) = (new.0, new.2);
                    }
                    if side.1 != 0 {
                        (f.y, f.h) = (new.1, new.3);
                    }
                }
                self.paint(id);
                // Mark the matching side on both fences.
                if let Some(r) = self.wins.iter().find(|w| w.id == id).map(|w| w.r) {
                    let t = view::px(2., s);
                    let edge = |s: Option<(i32, Why)>| match s {
                        Some((pos, Why::Edge(at, i))) => Some(Near { pos, line: Some((at, i)) }),
                        _ => None,
                    };
                    let mut lines = guides((edge(stop_w), edge(stop_h)), r, &others, t);
                    if let Some((_, Why::Size(i))) = stop_w {
                        lines.extend([r, others[i]].map(|r| (r.0, r.1 + r.3 - t, r.2, t)));
                    }
                    if let Some((_, Why::Size(i))) = stop_h {
                        lines.extend([r, open[i]].map(|r| (r.0 + r.2 - t, r.1, t, r.3)));
                    }
                    self.show_lines(&lines);
                }
                Drag::Size { id, from, start, side }
            }
            d => d,
        }
    }
    fn mouse_up(&mut self) {
        let p = cursor();
        self.show_lines(&[]);
        match self.drag.take() {
            Some(Drag::Press { id, hit, .. }) if self.hit(id, p) == Some(hit) => match hit {
                Hit::Tab(i) => {
                    if let Some(f) = self.st.fence(id) {
                        f.cur = i;
                    }
                    if let Some(w) = self.win(id) {
                        (w.look.scroll, w.look.hot) = (0, None);
                    }
                    self.save();
                    self.paint(id);
                }
                Hit::Roll => self.roll(id),
                Hit::Item(i) => {
                    let one = self.st.one_click;
                    let Some(t) = self.st.fence(id).map(|f| f.tab()) else { return };
                    if let Some(row) = t.plugin.as_ref().filter(|p| p.starts_with('@')).and_then(|_| t.rows.get(i)?.id.clone()) {
                        self.note_click(id, &row);
                    } else if let Some(row) = t.rows.get(i).filter(|r| r.input.is_some() || r.path.is_some()) {
                        if row.input.is_some() {
                            self.start_typing(id);
                        } else if one && let Some(p) = self.path_at(id, i) {
                            self.launch(&p);
                        }
                    } else if let Some(plugin) = &t.plugin {
                        if let Some(row) = t.rows.get(i).and_then(|r| r.id.as_ref()) {
                            let (plugin, row) = (plugin.clone(), row.clone());
                            self.host.click(&plugin, &row);
                        }
                    } else if one && let Some(path) = t.items.get(i).cloned() {
                        if let Some(p) = self.browse(id, path) {
                            self.launch(&p);
                        }
                    }
                }
                _ => {}
            },
            Some(Drag::Move { id, onto, .. }) => {
                self.mark(onto, None);
                if let Some(to) = onto
                    && let Some(k) = self.st.fences.iter().position(|f| f.id == id)
                {
                    let f = self.st.fences.remove(k);
                    if let Some(t) = self.st.fence(to) {
                        t.cur = t.tabs.len() + f.cur;
                        t.tabs.extend(f.tabs);
                    }
                    self.sync();
                }
                self.save();
            }
            Some(Drag::Size { .. }) => self.save(),
            _ => {}
        }
    }
    fn roll(&mut self, id: u32) {
        if let Some(f) = self.st.fence(id) {
            f.rolled = !f.rolled;
        }
        if let Some(w) = self.win(id) {
            w.look.peek = false;
        }
        self.save();
        self.paint(id);
    }

    /// The file behind an icon or a plugin's row.
    fn path_at(&mut self, id: u32, i: usize) -> Option<String> {
        let t = self.st.fence(id)?.tab();
        match &t.plugin {
            Some(_) => t.rows.get(i)?.path.as_ref().map(|p| p.trim_end_matches('\\').to_string()),
            None => t.items.get(i).cloned(),
        }
    }

    /* ---------- a plugin's text box ---------- */
    fn start_typing(&mut self, id: u32) {
        let Some(d) = self.desk else { return };
        if let Some(w) = self.win(id) {
            w.look.typing = true;
            focus(d.progman, w.hwnd);
            self.front = Some(unsafe { GetForegroundWindow() }.0 as isize);
        }
        self.paint(id);
    }
    /// Ends typing in a text box and renaming, keeping what was written.
    fn leave_text(&mut self) {
        self.front = None;
        self.end_rename(true);
        self.stop_typing();
    }
    fn stop_typing(&mut self) {
        let ids: Vec<u32> = self.wins.iter_mut().filter_map(|w| std::mem::take(&mut w.look.typing).then_some(w.id)).collect();
        ids.into_iter().for_each(|i| self.paint(i));
    }
    fn edit_input(&mut self, id: u32, change: impl FnOnce(&mut String)) {
        let Some(w) = self.win(id) else { return };
        let before = w.look.input.clone();
        change(&mut w.look.input);
        if w.look.input != before {
            let text = w.look.input.clone();
            (w.look.pick, w.look.scroll) = (0, 0);
            if let Some(p) = self.st.fence(id).and_then(|f| f.tab().plugin.clone()) {
                self.host.input(&p, &text);
            }
        }
        self.paint(id);
    }
    /// Returns a file to open.
    fn typing_key(&mut self, id: u32, vk: VIRTUAL_KEY) -> Option<String> {
        let w = self.wins.iter().position(|w| w.id == id && w.look.typing)?;
        let f = self.st.fences.iter().find(|f| f.id == id)?;
        let files: Vec<usize> = (0..f.tab().rows.len()).filter(|i| f.tab().rows[*i].path.is_some()).collect();
        let last = files.len().saturating_sub(1);
        let pick = self.wins[w].look.pick.min(last);
        let new = match vk {
            VK_DOWN => (pick + 1).min(last),
            VK_UP => pick.saturating_sub(1),
            VK_RETURN => return self.path_at(id, *files.get(pick)?),
            VK_ESCAPE => {
                if self.wins[w].look.input.is_empty() {
                    self.stop_typing();
                } else {
                    self.edit_input(id, String::clear);
                }
                return None;
            }
            _ => return None,
        };
        self.wins[w].look.pick = new;
        if let Some(i) = files.get(new) {
            self.reveal(id, *i);
        }
        self.paint(id);
        None
    }

    /* ---------- renaming ---------- */
    fn start_rename(&mut self, id: u32) {
        let Some(name) = self.st.fence(id).map(|f| f.tab().name.clone()) else { return };
        let Some(d) = self.desk else { return };
        if let Some(w) = self.win(id) {
            w.look.rename = Some(name);
            focus(d.progman, w.hwnd);
            self.front = Some(unsafe { GetForegroundWindow() }.0 as isize);
        }
        self.paint(id);
    }
    fn end_rename(&mut self, keep: bool) {
        let Some((id, text)) = self.wins.iter_mut().find_map(|w| w.look.rename.take().map(|t| (w.id, t))) else { return };
        if keep && !text.trim().is_empty() {
            if let Some(f) = self.st.fence(id) {
                f.tab_mut().name = text.trim().to_string();
            }
            self.save();
        }
        self.paint(id);
    }
    fn typed(&mut self, id: u32, ch: u32) {
        let main = self.main;
        let Some(w) = self.win(id) else { return };
        if w.look.typing {
            let pasted = if ch == 22 { shell::clipboard_text(main) } else { None };
            return self.edit_input(id, |t| match ch {
                8 => {
                    t.pop();
                }
                127 => t.clear(), // Ctrl+Backspace
                22 => t.push_str(&pasted.unwrap_or_default().chars().filter(|c| !c.is_control()).take(200).collect::<String>()),
                c => t.extend(char::from_u32(c).filter(|c| !c.is_control() && t.chars().count() < 200)),
            });
        }
        let Some(t) = &mut w.look.rename else { return };
        match ch {
            8 => {
                t.pop();
            }
            13 => return self.end_rename(true),
            27 => return self.end_rename(false),
            c => {
                if let Some(c) = char::from_u32(c).filter(|c| !c.is_control())
                    && t.chars().count() < 40
                {
                    t.push(c);
                }
            }
        }
        self.paint(id);
    }

    /* ---------- desktop background ---------- */
    fn draw_fence(&mut self, a: POINT, b: POINT, done: bool) {
        let (x, y, w, h) = (a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs());
        let s = self.screen_at(a.x, a.y).scale;
        let ok = w >= view::px(150., s) && h >= view::px(100., s);
        if !done {
            return self.band(x, y, w, h, s, if ok && self.st.draw_fences { "Release to create a fence" } else { "" });
        }
        self.band_off();
        if ok {
            let (mut x, mut y, mut w, mut h) = (x, y, w, h);
            if self.st.grid {
                let (o, step) = (self.screen_at(a.x, a.y).work, view::px(self.st.grid_size as f32, s));
                let (r, b) = (to_grid(x + w, o.0, step), to_grid(y + h, o.1, step));
                (x, y) = (to_grid(x, o.0, step), to_grid(y, o.1, step));
                (w, h) = (r - x, b - y);
            }
            let id = self.st.next_id();
            self.st.fences.push(Fence { id, x, y, w, h, tabs: vec![Tab::new("new fence")], ..Default::default() });
            self.save();
            self.sync();
            self.start_rename(id);
        }
    }

    /* ---------- menus ---------- */
    fn command(&mut self, id: u32, cmd: usize) {
        let Some(k) = self.st.fences.iter().position(|f| f.id == id) else { return };
        let names: HashMap<String, String> = self.items.iter().map(|(p, i)| (p.clone(), i.name.to_lowercase())).collect();
        let f = &mut self.st.fences[k];
        match cmd {
            1 => return self.roll(id),
            2 => f.tab_mut().list ^= true,
            3 => f.tab_mut().items.sort_by_key(|p| names.get(p).cloned()),
            4 => return self.start_rename(id),
            5 => {
                f.tabs.push(Tab::new("new tab"));
                f.cur = f.tabs.len() - 1;
                f.rolled = false;
                self.paint(id);
                return self.start_rename(id);
            }
            6 if f.tabs.len() > 1 => {
                let t = f.tabs.remove(f.cur);
                f.cur = 0;
                let new = Fence { x: f.x + 40, y: f.y + 40, w: f.w, h: f.h, group: f.group, tabs: vec![t], ..Default::default() };
                let id = self.st.next_id();
                self.st.fences.push(Fence { id, ..new });
            }
            9 => {
                if let Some(d) = f.tab().dir() {
                    shell::open(d);
                }
                return;
            }
            7 if f.note => {
                self.st.fences.remove(k);
            }
            7 => {
                if let Some(p) = f.tab().plugin.clone() {
                    return self.toggle_plugin(&p);
                }
                // Its icons go to another fence; files are never touched.
                f.tabs.remove(f.cur);
                f.cur = 0;
                if f.tabs.is_empty() {
                    self.st.fences.remove(k);
                }
                let items: Vec<Item> = self.items.values().cloned().collect();
                self.st.reconcile(&items);
            }
            _ => return,
        }
        self.save();
        self.sync();
    }
    fn tray_command(&mut self, cmd: usize) {
        match cmd {
            20 => {
                self.hidden = !self.hidden;
                return self.paint_all();
            }
            21 => {
                let (x, y, w, h) = self.screens.iter().find(|s| s.primary).unwrap_or(&self.screens[0]).work;
                let c = POINT { x: x + w / 2 - 180, y: y + h / 2 - 120 };
                return self.draw_fence(c, POINT { x: c.x + 460, y: c.y + 320 }, true);
            }
            30 => self.st.style = IconStyle::Original,
            31 => self.st.style = IconStyle::Pixel,
            32 => self.st.style = IconStyle::Phosphor,
            40..50 if cmd - 40 < ACCENTS.len() => self.st.accent = ACCENTS[cmd - 40].1,
            50 => self.st.wallpaper = Wallpaper::Animated,
            51 => self.st.wallpaper = Wallpaper::Still,
            52 => self.st.wallpaper = Wallpaper::Off,
            60..70 if cmd - 60 < SCENES.len() => self.st.scene = SCENES[cmd - 60].1,
            _ => return,
        }
        self.restyle();
    }
    /// Apply changed looks and options everywhere.
    fn restyle(&mut self) {
        self.save();
        self.native_icons();
        let _ = self.pond.send((self.st.wallpaper, self.st.accent, self.st.scene));
        let restyled: Vec<_> = self.icons.iter().map(|(k, i)| (k.clone(), self.style(&i.original))).collect();
        for (k, img) in restyled {
            let i = self.icons.get_mut(&k).unwrap();
            i.styled = img;
            i.tinted.clear();
        }
        self.paint_all();
        self.panel_paint();
    }
}

fn close(h: HWND) {
    unsafe {
        let _ = windows::Win32::System::Ole::RevokeDragDrop(h);
        let _ = DestroyWindow(h);
    }
}
fn child(d: Desktop) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?.into();
        let ex = WS_EX_LAYERED | WS_EX_NOACTIVATE;
        let r = CreateWindowExW(ex, FENCE_CLASS, w!("DUCKDOCK"), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 1, 1, Some(d.view), None, Some(inst), None);
        if let Err(e) = &r {
            eprintln!("could not create a window on the desktop: {e}");
        }
        if let Ok(h) = r {
            let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        r.ok()
    }
}

/// Shows a menu and returns the chosen command. Entries: (id, text, ticked); id 0 is a line.
fn popup(owner: HWND, p: POINT, groups: &[(&str, &[(usize, &str, bool)])]) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for (name, entries) in groups {
            let into = if name.is_empty() { menu } else { CreatePopupMenu().unwrap_or(menu) };
            for (id, text, tick) in *entries {
                let flags = if *id == 0 { MF_SEPARATOR } else if *tick { MF_CHECKED } else { MF_STRING };
                let _ = AppendMenuW(into, flags, *id, &HSTRING::from(*text));
            }
            if into != menu {
                let _ = AppendMenuW(menu, MF_POPUP, into.0 as usize, &HSTRING::from(*name));
            }
        }
        let _ = SetForegroundWindow(owner);
        let r = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, p.x, p.y, owner, None);
        let _ = DestroyMenu(menu);
        r.0 as usize
    }
}
fn fence_menu(id: u32) {
    let Some(Some((main, rolled, list, many, portal, plugin))) = with(|a| {
        let main = a.main;
        a.drag = None;
        a.st.fence(id).map(|f| (main, f.rolled, f.tab().list, f.tabs.len() > 1, f.tab().folder.is_some(), f.tab().plugin.is_some()))
    }) else {
        return;
    };
    let mut e = vec![(1, if rolled { "Unroll" } else { "Roll up" }, false)];
    if !plugin {
        e.push((2, if list { "Show as icons" } else { "Show as a list (dir)" }, false));
    }
    match (portal, plugin) {
        (true, _) => e.push((9, "Open this folder", false)),
        (_, false) => e.push((3, "Sort by name", false)),
        _ => {}
    }
    e.extend([(4, "Rename", false), (0, "", false), (5, "Add a tab", false), (8, "Add a folder portal…", false)]);
    if many {
        e.push((6, "Move tab to its own fence", false));
    }
    e.push((7, if plugin { "Turn off this plugin" } else if many { "Remove this tab" } else { "Remove this fence" }, false));
    e.extend([(0, "", false), (10, "Settings…", false)]);
    let groups = with(|a| a.st.groups.clone()).unwrap_or_default();
    let mine = with(|a| a.st.fence(id).map_or(0, |f| f.group));
    let list: Vec<_> = groups.iter().map(|g| (100 + g.id as usize, g.name.as_str(), Some(g.id) == mine)).collect();
    let cmd = popup(main, cursor(), &[("", &e), ("Group", &list)]);
    match cmd {
        100.. => {
            with(|a| a.assign(id, cmd as u32 - 100));
            return;
        }
        8 => return ask_portal(Some(id)),
        10 => return panel::open(),
        _ => {}
    }
    with(|a| a.command(id, cmd));
}
/// The dialog runs its own message loop, so the app must not be in use here.
fn ask_portal(into: Option<u32>) {
    let Some(main) = with(|a| a.main) else { return };
    if let Some(dir) = shell::pick_folder(main) {
        with(|a| {
            a.add_portal(dir, into);
            a.panel_paint();
        });
    }
}
fn tray_menu() {
    let Some((main, hidden, s)) = with(|a| (a.main, a.hidden, a.st.clone())) else { return };
    let accents: Vec<_> = ACCENTS.iter().enumerate().map(|(k, (n, a))| (40 + k, *n, s.accent == *a)).collect();
    let mut walls = vec![
        (50, "Animated", s.wallpaper == Wallpaper::Animated),
        (51, "Still", s.wallpaper == Wallpaper::Still),
        (52, "Off", s.wallpaper == Wallpaper::Off),
        (0, "", false),
    ];
    walls.extend(SCENES.iter().enumerate().map(|(k, (n, v))| (60 + k, *n, s.scene == *v)));
    let cmd = popup(
        main,
        cursor(),
        &[
            ("", &[(23, "Settings…", false), (0, "", false), (20, if hidden { "Show fences" } else { "Hide fences" }, false), (21, "New fence", false), (24, "New folder portal…", false), (0, "", false)]),
            ("Wallpaper", &walls),
            (
                "Icon style",
                &[
                    (30, "Original", s.style == IconStyle::Original),
                    (31, "Pixel", s.style == IconStyle::Pixel),
                    (32, "Phosphor", s.style == IconStyle::Phosphor),
                ],
            ),
            ("Accent", &accents),
            ("", &[(0, "", false), (99, "Quit", false)]),
        ],
    );
    if cmd == 99 {
        unsafe {
            let _ = DestroyWindow(main);
        }
    } else if cmd == 23 {
        panel::open();
    } else if cmd == 24 {
        ask_portal(None);
    } else {
        with(|a| a.tray_command(cmd));
    }
}

/* ---------- window procedures ---------- */
unsafe extern "system" fn fence_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    #[cfg(debug_assertions)]
    if real_input(msg) {
        return LRESULT(0);
    }
    let id = || with(|a| a.wins.iter().find(|w| w.hwnd == h).map(|w| w.id)).flatten();
    let handled = match msg {
        WM_SETCURSOR => {
            let side = id().and_then(|i| with(|a| a.hit(i, cursor())).flatten());
            let shape = match side {
                Some(Hit::Side(_, 0)) => IDC_SIZEWE,
                Some(Hit::Side(0, _)) => IDC_SIZENS,
                Some(Hit::Side(a, b)) if a == b => IDC_SIZENWSE,
                Some(Hit::Side(..)) => IDC_SIZENESW,
                _ => IDC_ARROW,
            };
            unsafe {
                if let Ok(c) = LoadCursorW(None, shape) {
                    SetCursor(Some(c));
                }
            }
            true
        }
        WM_LBUTTONDOWN => id().map(|i| with(|a| a.mouse_down(i))).is_some(),
        #[cfg(debug_assertions)]
        WM_MOUSEMOVE if dnd::simulate(false) => true,
        #[cfg(debug_assertions)]
        WM_LBUTTONUP if dnd::simulate(true) => true,
        WM_MOUSEMOVE => {
            if let Some(i) = id()
                && !(DOWN.load(Relaxed) && DRAGGED.load(Relaxed)) // drawing over it is not pointing at it
                && let Some(path) = with(|a| a.mouse_move(i)).flatten()
            {
                dnd::start(h, &path);
            }
            true
        }
        WM_LBUTTONUP => {
            let press = with(|a| if let Some(Drag::Press { id, hit: Hit::Menu, .. }) = a.drag { Some(id) } else { None }).flatten();
            // Finish the drag before giving up the capture.
            if press.is_none() {
                with(|a| a.mouse_up());
            }
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(i) = press {
                fence_menu(i);
            }
            true
        }
        WM_CAPTURECHANGED => {
            with(|a| a.show_lines(&[]));
            true
        }
        WM_LBUTTONDBLCLK => {
            if let Some(i) = id() {
                let path = with(|a| match a.hit(i, cursor()) {
                    Some(Hit::Item(k)) if !a.st.one_click => a.path_at(i, k).and_then(|p| a.browse(i, p)),
                    Some(Hit::Head | Hit::Tab(_)) => {
                        a.roll(i);
                        None
                    }
                    _ => None,
                });
                if let Some(Some(p)) = path {
                    with(|a| a.launch(&p));
                }
            }
            true
        }
        WM_RBUTTONUP => {
            if let Some(i) = id() {
                let p = cursor();
                let item = with(|a| {
                    let main = a.main;
                    match a.hit(i, p) {
                        Some(Hit::Item(k)) => a.path_at(i, k).filter(|p| !p.ends_with(UP)).map(|p| (main, p)),
                        _ => None,
                    }
                });
                match item.flatten() {
                    Some((main, path)) => {
                        if let Err(e) = shell::context_menu(main, &path, p.x, p.y) {
                            eprintln!("menu for {path}: {e}");
                        }
                    }
                    None => fence_menu(i),
                }
            }
            true
        }
        WM_XBUTTONUP if w.0 >> 16 & 1 != 0 => {
            // The "back" button of the mouse goes up too.
            if let Some(i) = id() {
                with(|a| {
                    let up = a.st.fence(i).and_then(|f| f.tab().at.as_ref().map(|d| format!("{d}{UP}")));
                    up.and_then(|u| a.browse(i, u))
                });
            }
            true
        }
        WM_MOUSEWHEEL => {
            if let Some(i) = id() {
                with(|a| {
                    let step = (w.0 >> 16) as i16 as i32;
                    if let Some(f) = a.win(i) {
                        f.look.scroll -= (step as f32 / 120. * 84. * f.scale) as i32;
                    }
                    a.paint(i); // also keeps the scroll position in range
                });
            }
            true
        }
        WM_MOUSELEAVE => {
            if let Some(i) = id() {
                with(|a| {
                    if let Some(w) = a.win(i) {
                        (w.look.hover, w.look.peek, w.look.hot) = (false, false, None);
                        w.left = Instant::now();
                    }
                    a.paint(i);
                });
            }
            unsafe {
                let _ = KillTimer(Some(h), 1);
            }
            true
        }
        WM_TIMER if w.0 == 2 => {
            if let Some(i) = id() {
                with(|a| a.fade_step(i));
            }
            true
        }
        WM_TIMER => {
            unsafe {
                let _ = KillTimer(Some(h), 1);
            }
            if let Some(i) = id() {
                with(|a| {
                    let rolled = a.st.peek && a.st.fence(i).is_some_and(|f| f.rolled);
                    if let Some(w) = a.win(i) {
                        w.look.peek = rolled && w.look.hover;
                    }
                    a.paint(i);
                });
            }
            true
        }
        WM_CHAR => id().map(|i| with(|a| a.typed(i, w.0 as u32))).is_some(),
        WM_KEYDOWN => {
            if let Some(p) = id().and_then(|i| with(|a| a.typing_key(i, VIRTUAL_KEY(w.0 as u16))).flatten()) {
                shell::open(&p);
            }
            true
        }
        WM_KILLFOCUS => {
            with(|a| {
                a.end_rename(true);
                a.stop_typing();
            });
            true
        }
        _ => false,
    };
    if handled { LRESULT(0) } else { unsafe { DefWindowProcW(h, msg, w, l) } }
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ICON => unsafe {
            SetTimer(Some(h), 2, 40, None); // a moment later, together with the next ones
        },
        WM_TIMER if w.0 == 2 => {
            unsafe {
                let _ = KillTimer(Some(h), 2);
            }
            ICONS_DUE.store(false, Relaxed);
            with(|a| {
                let mut new = vec![];
                while let Ok((path, original)) = a.got_icons.try_recv() {
                    let styled = a.style(&original);
                    a.icons.insert(path.clone(), Icons { original, styled, tinted: HashMap::new() });
                    new.push(path);
                }
                let ids: Vec<u32> = a.st.fences.iter().filter(|f| f.tab().items.iter().any(|i| new.contains(i))).map(|f| f.id).collect();
                ids.into_iter().for_each(|i| a.paint(i));
                a.panel_icons();
            });
        }
        WM_TIMER if w.0 == BAND_TIMER => unsafe {
            let _ = KillTimer(Some(h), BAND_TIMER);
            DRAWN.store(0, Relaxed);
            SendMessageW(h, WM_DESK, Some(WPARAM(DRAG_ON)), Some(LPARAM(START.load(Relaxed))));
        },
        WM_TIMER if w.0 == DESKTOP_TIMER => {
            with(|a| {
                if Desktop::find().is_some() {
                    unsafe {
                        let _ = KillTimer(Some(h), DESKTOP_TIMER);
                    }
                    a.rebuild();
                }
            });
        }
        // The fences and their icons are on the screen by now.
        WM_TIMER if w.0 == PLUGIN_TIMER => {
            unsafe {
                let _ = KillTimer(Some(h), PLUGIN_TIMER);
            }
            with(|a| a.load_plugins());
        }
        WM_TIMER => {
            with(|a| {
                if !a.desk.is_some_and(|d| d.alive()) {
                    return a.wait_for_desktop(); // Explorer restarted
                }
                a.native_icons();
                a.host.sample();
                // A minute after the start, when the computer is less busy, then every six hours.
                if a.ticks % 14_400 == 40 {
                    a.check_updates(false);
                }
                // Another program came to the front since typing began, for example with Alt+Tab.
                let front = unsafe { GetForegroundWindow() }.0 as isize;
                if a.front.is_some_and(|f| f != front) {
                    a.leave_text();
                }
                a.panel_usage();
                a.ticks += 1;
                a.hurry = a.hurry.saturating_sub(1);
                if a.hurry > 0 || a.ticks % 4 == 0 {
                    a.poll_folders();
                }
                let now = shell::fingerprint();
                if now.is_some() && now != a.seen && a.drag.is_none() {
                    a.rescan();
                }
            });
        }
        WM_FOLDER => {
            with(|a| a.folder_news());
        }
        WM_PLUGIN => {
            with(|a| a.plugin_news());
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with(|a| {
                if App::read_screens(a.st.ui_size) != a.screens {
                    a.rebuild();
                }
            });
        }
        WM_UPDATE => {
            with(|a| a.update_news());
        }
        WM_CLICK => {
            let p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
            with(|a| {
                // Windows does not always move the keyboard away from a window on the desktop.
                let here = a.wins.iter().find(|w| w.look.typing || w.look.rename.is_some()).filter(|w| !inside(w.r, p)).map(|w| w.id);
                if here.is_some() {
                    a.leave_text();
                }
                a.deselect(Some(p));
            });
        }
        WM_DESK => {
            let at = |v: isize| POINT { x: v as i16 as i32, y: (v >> 16) as i16 as i32 };
            let (a, mut b) = (at(l.0), at(l.0 >> 32));
            let mut kind = w.0;
            if kind == DRAG_ON {
                WAITING.store(false, Relaxed);
                if !DOWN.load(Relaxed) {
                    return LRESULT(0); // the end of it is next
                }
                // More often than the screen changes makes no sense. The timer shows the last position.
                let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } as isize;
                unsafe {
                    if now - DRAWN.load(Relaxed) < 6 {
                        SetTimer(Some(h), BAND_TIMER, 10, None);
                        return LRESULT(0);
                    }
                }
                DRAWN.store(now, Relaxed);
                (kind, b) = (1, at(POINTER.load(Relaxed)));
            }
            if kind != 0 {
                unsafe {
                    let _ = KillTimer(Some(h), BAND_TIMER);
                }
            }
            with(|app| match kind {
                DRAG_LOST => app.band_off(),
                _ if !app.st.replace_icons => {} // Windows icons are in use: leave the mouse to them
                0 if !app.st.hide_on_double => {}
                0 => {
                    app.hidden = !app.hidden;
                    app.paint_all();
                }
                2 if !app.st.draw_fences => app.band_off(),
                k if !app.hidden => app.draw_fence(a, b, k == 2),
                _ => {}
            });
        }
        WM_TRAY => match l.0 as u32 {
            WM_RBUTTONUP => tray_menu(),
            WM_LBUTTONUP => panel::open(),
            _ => {}
        },
        WM_SETTINGS => panel::open(),
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM if shell::menu_message(msg, w, l) => {}
        #[cfg(debug_assertions)]
        m if m == WM_APP + 9 => FAKE.store(l.0, Relaxed),
        #[cfg(debug_assertions)]
        m if m == WM_APP + 13 => {
            // A pretend mouse on the empty desktop: 0 = down, 1 = move, 2 = up.
            let p = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
            match w.0 {
                0 => {
                    DRAGGED.store(false, Relaxed);
                    START.store(pack(p), Relaxed);
                    DOWN.store(true, Relaxed);
                }
                1 => moved(p),
                _ => released(p),
            }
        }
        #[cfg(debug_assertions)]
        m if m == WM_APP + 10 => panel::open(),
        // How visible a fence is right now, in percent.
        #[cfg(debug_assertions)]
        // Whether someone is typing in a fence.
        #[cfg(debug_assertions)]
        m if m == WM_APP + 12 && w.0 == 1 => {
            return LRESULT(with(|a| a.wins.iter().filter(|w| w.look.sel.is_some()).count()).unwrap_or(0) as isize);
        }
        m if m == WM_APP + 12 => {
            return LRESULT(with(|a| a.wins.iter().any(|w| w.look.typing || w.look.rename.is_some())).unwrap_or(false) as isize);
        }
        m if m == WM_APP + 11 => {
            let seen = with(|a| a.win(w.0 as u32).map_or(-1., |w| w.seen * 100.));
            return LRESULT(seen.unwrap_or(-1.).round() as isize);
        }
        WM_DESTROY => {
            tray(h, NIM_DELETE);
            with(|a| {
                a.save();
                a.st.plugins.clone().iter().for_each(|p| a.host.stop(p));
                if let Some(d) = a.desk {
                    d.show_icons(shell::user_wants_icons());
                }
            });
            unsafe { PostQuitMessage(0) };
        }
        m if m != 0 && m == TASKBAR.load(Relaxed) => tray(h, NIM_ADD),
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    LRESULT(0)
}

fn tray(h: HWND, what: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        for (a, b) in d.szTip.iter_mut().zip("DUCKDOCK".encode_utf16()) {
            *a = b;
        }
        if what != NIM_DELETE {
            let mut c = Canvas::new(32, 32);
            c.duck(0, 0, 32, Accent::Green.theme().green);
            let color = CreateBitmap(32, 32, 1, 32, Some(c.px.as_ptr() as *const _));
            let mask = CreateBitmap(32, 32, 1, 1, Some([0u8; 128].as_ptr() as *const _));
            d.hIcon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmColor: color, hbmMask: mask, ..Default::default() }).unwrap_or_default();
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
        }
        let _ = Shell_NotifyIconW(what, &d);
        if !d.hIcon.is_invalid() {
            let _ = DestroyIcon(d.hIcon);
        }
    }
}

/* ---------- mouse on the empty desktop ---------- */
static ICONS_DUE: AtomicBool = AtomicBool::new(false);
static TASKBAR: AtomicU32 = AtomicU32::new(0);
const DESKTOP_TIMER: usize = 3;
const PLUGIN_TIMER: usize = 4;
const BAND_TIMER: usize = 5;
/// The mouse moved while drawing: go and look where it is now. One at a time, however fast it moves.
const DRAG_ON: usize = 3;
/// Another program came to the front in the middle of it.
const DRAG_LOST: usize = 4;
static WAITING: AtomicBool = AtomicBool::new(false);
static POINTER: AtomicIsize = AtomicIsize::new(0);
static DRAWN: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static DOWN: AtomicBool = AtomicBool::new(false);
static DRAGGED: AtomicBool = AtomicBool::new(false);
static START: AtomicIsize = AtomicIsize::new(0);
static LAST: AtomicIsize = AtomicIsize::new(0);
static LAST_TIME: AtomicIsize = AtomicIsize::new(0);

fn pack(p: POINT) -> isize {
    (p.x as u16 as isize) | (p.y as u16 as isize) << 16
}
fn far(a: isize, b: POINT) -> bool {
    let (x, y) = (a as i16 as i32, (a >> 16) as i16 as i32);
    (x - b.x).abs() + (y - b.y).abs() > 8
}
fn is_desktop(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut name) } as usize;
    ["SHELLDLL_DefView", "SysListView32", "Progman", "WorkerW", "DuckdockPond"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
}
/// The left button went down: perhaps the start of a new fence, or half of a double click.
fn pressed(p: POINT, time: u32) {
    let desk = is_desktop(unsafe { WindowFromPoint(p) });
    DOWN.store(desk, Relaxed);
    DRAGGED.store(false, Relaxed);
    START.store(pack(p), Relaxed);
    if desk {
        let quick = time.wrapping_sub(LAST_TIME.load(Relaxed) as u32) < unsafe { GetDoubleClickTime() };
        if quick && !far(LAST.load(Relaxed), p) {
            tell(0, pack(p) | pack(p) << 32);
            DOWN.store(false, Relaxed);
            LAST_TIME.store(0, Relaxed);
        } else {
            LAST_TIME.store(time as isize, Relaxed);
            LAST.store(pack(p), Relaxed);
        }
    }
}

thread_local! {
    static HOOK: std::cell::Cell<Option<HHOOK>> = const { std::cell::Cell::new(None) };
}
/// Watching the mouse wakes this program at every move, also in games. Only the desktop needs it,
/// so it stops as soon as another program is in front.
fn watch_mouse() {
    unsafe {
        let front = GetForegroundWindow();
        let mut owner = 0;
        GetWindowThreadProcessId(front, Some(&mut owner));
        let want = owner == GetCurrentProcessId() || is_desktop(front);
        match (want, HOOK.get()) {
            (true, None) => {
                // The click that brought the desktop to the front came before the hook. Zero when there was none.
                let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
                let state = GetAsyncKeyState(button.0 as i32);
                HOOK.set(SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0).ok());
                let mut p = POINT::default();
                if state != 0 && GetCursorPos(&mut p).is_ok() {
                    pressed(p, GetTickCount());
                    if state >= 0 {
                        DOWN.store(false, Relaxed); // released again already
                    }
                }
            }
            (false, Some(h)) => {
                let _ = UnhookWindowsHookEx(h);
                HOOK.set(None);
                if DOWN.swap(false, Relaxed) && DRAGGED.load(Relaxed) {
                    tell(DRAG_LOST, 0);
                }
            }
            // Forget clicks made in other programs: the state remembers one until it is asked.
            (false, None) => _ = GetAsyncKeyState(VK_LBUTTON.0 as i32) | GetAsyncKeyState(VK_RBUTTON.0 as i32),
            _ => {}
        }
    }
}
unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    watch_mouse();
}
fn tell(kind: usize, ends: isize) {
    let _ = unsafe { PostMessageW(Some(HWND(MAIN.load(Relaxed) as *mut _)), WM_DESK, WPARAM(kind), LPARAM(ends)) };
}
fn moved(p: POINT) {
    if DOWN.load(Relaxed) && (DRAGGED.load(Relaxed) || far(START.load(Relaxed), p)) {
        DRAGGED.store(true, Relaxed);
        POINTER.store(pack(p), Relaxed);
        if !WAITING.swap(true, Relaxed) {
            tell(DRAG_ON, START.load(Relaxed));
        }
    }
}
fn released(p: POINT) {
    if DOWN.swap(false, Relaxed) && DRAGGED.load(Relaxed) {
        tell(2, START.load(Relaxed) | pack(p) << 32);
    }
}
/// Only watches. Every event is passed on unchanged.
unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == 0 {
            let e = &*(l.0 as *const MSLLHOOKSTRUCT);
            if [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN].contains(&(w.0 as u32)) {
                let _ = PostMessageW(Some(HWND(MAIN.load(Relaxed) as *mut _)), WM_CLICK, WPARAM(0), LPARAM(pack(e.pt)));
            }
            match w.0 as u32 {
                WM_LBUTTONDOWN => pressed(e.pt, e.time),
                WM_MOUSEMOVE => moved(e.pt),
                WM_LBUTTONUP => released(e.pt),
                _ => {}
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/* ---------- start ---------- */
pub fn run(file: PathBuf) -> Result<()> {
    unsafe {
        windows::Win32::System::Ole::OleInitialize(None)?; // also needed for drag and drop
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        for (name, style, f) in [(MAIN_CLASS, WNDCLASS_STYLES(0), main_proc as unsafe extern "system" fn(_, _, _, _) -> _), (FENCE_CLASS, CS_DBLCLKS, fence_proc), (panel::CLASS, CS_DROPSHADOW, panel::proc)] {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style,
                lpfnWndProc: Some(f),
                hInstance: inst,
                hCursor: arrow,
                lpszClassName: name,
                ..Default::default()
            });
        }
        let main = CreateWindowExW(WS_EX_TOOLWINDOW, MAIN_CLASS, w!("DUCKDOCK"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None)?;
        MAIN.store(main.0 as isize, Relaxed);

        let icon_file = file.with_file_name("icons.bin");
        let (want_icons, jobs) = channel::<(String, String, i32)>();
        let (done, got_icons) = channel();
        let target = main.0 as isize;
        std::thread::spawn(move || {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // The saved icons and the helper take memory only while icons are being fetched.
            while let Ok(first) = jobs.recv() {
                let mut fetcher = icons::Fetcher::default();
                let mut saved = icons::Cache::load(icon_file.clone());
                let mut next = Some(first);
                while let Some((key, path, n)) = next.take().or_else(|| jobs.recv_timeout(Duration::from_secs(3)).ok()) {
                    // One icon stands for all files of a kind, whichever of them was first.
                    let stamp = if key.starts_with('*') { Some(0) } else { icons::stamp(&path) };
                    let now = icons::now();
                    let img = stamp.and_then(|s| saved.get(&key, n, s, now)).or_else(|| {
                        let img = fetcher.get(&path, n)?;
                        if let Some(s) = stamp {
                            saved.put(&key, n, s, now, &img);
                        }
                        Some(img)
                    });
                    if let Some(img) = img {
                        let _ = done.send((key, img));
                        if ICONS_DUE.swap(true, Relaxed) {
                            continue; // the app has not looked yet and will find this one too
                        }
                        let _ = PostMessageW(Some(HWND(target as *mut _)), WM_ICON, WPARAM(0), LPARAM(0));
                    }
                }
                saved.save(icons::now()); // a quiet moment
                drop((saved, fetcher));
                shell::give_back_memory();
            }
        });

        let (want_folders, dirs) = channel::<String>();
        let (listed, got_folders) = channel();
        std::thread::spawn(move || {
            for dir in dirs {
                let items = shell::list_folder(&dir);
                let _ = listed.send((dir, items));
                let _ = PostMessageW(Some(HWND(target as *mut _)), WM_FOLDER, WPARAM(0), LPARAM(0));
            }
        });
        let (tell, news) = channel();
        let host = Host::new(file.with_file_name("logs"), tell, || {
            let _ = PostMessageW(Some(HWND(MAIN.load(Relaxed) as *mut _)), WM_PLUGIN, WPARAM(0), LPARAM(0));
        });

        let target = if cfg!(debug_assertions) { file.with_file_name("duckdock.exe") } else { std::env::current_exe().unwrap_or_default() };
        let (updates, found) = update::start(target);

        let saved = State::load(&file);
        let first = saved.is_none();
        let st = saved.unwrap_or_default();
        let pond = wallpaper::start((st.wallpaper, st.accent, st.scene));
        let screens = App::read_screens(st.ui_size);
        let app = App {
            st,
            file,
            items: HashMap::new(),
            icons: HashMap::new(),
            asked: HashSet::new(),
            folders: HashMap::new(),
            extra: HashMap::new(),
            folders_due: 0,
            ticks: 0,
            want_folders,
            got_folders,
            host,
            plugins: vec![],
            problems: vec![],
            news,
            panel: None,
            seen: None,
            fonts: Fonts::new(Some("C:\\Windows\\Fonts\\segoeui.ttf".into())),
            wins: vec![],
            desk: Desktop::find(),
            screens,
            main,
            ghost: None,
            band: None,
            lines: vec![],
            expected: None,
            hurry: 0,
            front: None,
            updates,
            found,
            update_status: "Not checked yet.".into(),
            update_step: Step::Check,
            restart_when_ready: false,
            pending: None,
            drag: None,
            hidden: false,
            want_icons,
            got_icons,
            pond,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with(|a| {
            a.rescan();
            a.native_icons();
            a.poll_folders();
            if a.desk.is_none() {
                a.wait_for_desktop();
            }
            a.after_update();
            autostart::keep(first);
            if first {
                a.welcome();
            }
        });
        // Explorer tells everyone when there is a new taskbar: after it restarted, or at sign-in.
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        tray(main, NIM_ADD);
        SetTimer(Some(main), PLUGIN_TIMER, 150, None);
        SetTimer(Some(main), 1, 1500, None);
        std::thread::spawn(|| {
            // Own thread, so a slow moment in the app never slows the mouse.
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT);
            SetTimer(None, 0, 3000, None); // in case Windows kept a change to itself
            watch_mouse();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_TIMER {
                    watch_mouse();
                }
            }
        });

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

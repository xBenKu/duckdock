//! The settings window: drawing is in settings.rs, this connects it to Windows and the app.
use super::*;
use crate::settings::{self, Act, Info, Page, Section, Toggle};

pub const CLASS: PCWSTR = if DEV { w!("DuckdockSettingsDev") } else { w!("DuckdockSettings") };

pub struct Panel {
    hwnd: HWND,
    page: Page,
    hits: Vec<(Rect, Act)>,
    max: i32,
    scale: f32,
    sliding: Option<Act>,
}

pub fn open() {
    let Some(Some((main, s))) = with(|a| {
        if let Some(p) = &a.panel {
            focus(p.hwnd, p.hwnd);
            return None;
        }
        let p = cursor();
        Some((a.main, a.screen_at(p.x, p.y)))
    }) else {
        return;
    };
    let _ = main;
    autostart::forget();
    let scale = fitting(s.scale, s.work);
    let (w, h) = (view::px(settings::SIZE.0, scale), view::px(settings::SIZE.1, scale));
    let (x, y) = (s.work.0 + (s.work.2 - w) / 2, s.work.1 + (s.work.3 - h) / 2);
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let title = w!("DUCKDOCK settings");
        let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, CLASS, title, WS_POPUP | WS_SYSMENU, x, y, w, h, None, None, Some(inst.into()), None) else {
            return;
        };
        with(|a| {
            let page = Page { section: Section::Appearance, hot: None, focus: None, edit: None, scroll: 0, group: 0 };
            a.panel = Some(Panel { hwnd, page, hits: vec![], max: 0, scale, sliding: None });
            a.panel_paint();
            a.wake(); // every fence is visible while settings are open
        });
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        focus(hwnd, hwnd);
    }
}

/// The settings have to fit on the monitor whatever the scaling.
fn fitting(scale: f32, (_, _, w, h): (i32, i32, i32, i32)) -> f32 {
    scale.min(w as f32 / settings::SIZE.0).min(h as f32 / settings::SIZE.1)
}

impl App {
    /// After a change of size, or on a monitor with another scaling. Keeps the top left corner.
    fn fit_panel(&mut self, monitor: Option<f32>) {
        let Some(p) = &self.panel else { return };
        let (hwnd, mut r) = (p.hwnd, RECT::default());
        unsafe {
            let _ = GetWindowRect(hwnd, &mut r);
        }
        let s = self.screen_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let scale = fitting(monitor.map_or(s.scale, |m| m * self.st.ui_size as f32 / 100.), s.work);
        let (w, h) = (view::px(settings::SIZE.0, scale), view::px(settings::SIZE.1, scale));
        let (x, y) = (r.left.min(s.work.0 + s.work.2 - w).max(s.work.0), r.top.min(s.work.1 + s.work.3 - h).max(s.work.1));
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        if let Some(p) = &mut self.panel {
            p.scale = scale;
        }
    }
    pub(super) fn panel_paint(&mut self) {
        let Some(mut p) = self.panel.take() else { return };
        // The same few icons every time, not whatever the map returns first.
        let mut names: Vec<&Item> = self.items.values().filter(|i| self.icons.contains_key(&i.path)).collect();
        names.sort_by(|a, b| a.name.cmp(&b.name));
        let preview: Vec<Label> = names
            .iter()
            .step_by((names.len() / 8).max(1))
            .filter_map(|i| {
                let c = self.icons.get(&i.path)?;
                Some(Label { name: &i.name, ext: &i.ext, size: None, when: "", img: Some(&c.styled), original: Some(&c.original) })
            })
            .collect();
        let running = |id: &str| self.host.is_running(id);
        let info = Info {
            st: &self.st,
            autostart: autostart::on(),
            preview: &preview,
            plugins: &self.plugins,
            problems: &self.problems,
            running: &running,
            usage: &|id| self.host.usage(id),
            own: self.host.own_usage(),
            update: &self.update_status,
            step: self.update_step,
        };
        let mut d = settings::draw(&info, &p.page, p.scale, &mut self.fonts);
        if p.page.scroll > d.max_scroll {
            p.page.scroll = d.max_scroll;
            d = settings::draw(&info, &p.page, p.scale, &mut self.fonts);
        }
        (p.hits, p.max) = (d.hits, d.max_scroll);
        unsafe {
            let _ = SetWindowPos(p.hwnd, None, 0, 0, d.canvas.w, d.canvas.h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        shell::present(p.hwnd, &d.canvas, 255, None);
        self.panel = Some(p);
    }
    /// New numbers for the plugins page.
    pub(super) fn panel_usage(&mut self) {
        if self.panel.as_ref().is_some_and(|p| p.page.section == Section::Plugins) {
            self.panel_paint();
        }
    }
    /// New icons arrived: refresh the preview if it is showing.
    pub(super) fn panel_icons(&mut self) {
        if self.panel.as_ref().is_some_and(|p| p.page.section == Section::Appearance) {
            self.panel_paint();
        }
    }
    /// Keep or drop the text being typed.
    fn end_edit(&mut self, keep: bool) {
        let Some((act, text)) = self.panel.as_mut().and_then(|p| p.page.edit.take()) else { return };
        if keep {
            match act {
                Act::EditTab(k) if !text.trim().is_empty() => {
                    if let Some(r) = self.st.rules.get_mut(k) {
                        r.tab = text.trim().trim_start_matches('/').into();
                    }
                }
                Act::EditWords(k) => {
                    if let Some(r) = self.st.rules.get_mut(k) {
                        r.set_words(&text);
                    }
                }
                Act::GroupName(id) if !text.trim().is_empty() => {
                    if let Some(g) = self.st.groups.iter_mut().find(|g| g.id == id) {
                        g.name = text.trim().into();
                    }
                }
                Act::GroupHex(id) => {
                    if let (Some(g), Some(c)) = (self.st.groups.iter_mut().find(|g| g.id == id), from_hex(&text)) {
                        g.color = Some(c);
                        self.paint_all();
                    }
                }
                _ => {}
            }
            self.save();
        }
    }
    fn start_edit(&mut self, act: Act) {
        let text = match act {
            Act::EditTab(k) => self.st.rules.get(k).map(|r| r.tab.clone()),
            Act::EditWords(k) => self.st.rules.get(k).map(Rule::words),
            Act::GroupName(id) => Some(self.st.group(id).name.clone()),
            Act::GroupHex(id) => Some(self.st.group(id).color.map_or_else(|| "#".into(), hex)),
            _ => None,
        };
        if let (Some(p), Some(t)) = (&mut self.panel, text) {
            p.page.edit = Some((act, t));
        }
    }
    fn slide(&mut self, x: i32) {
        let Some(p) = &self.panel else { return };
        let Some(what) = &p.sliding else { return };
        let Some((r, _)) = p.hits.iter().find(|(_, a)| a == what) else { return };
        let (value, from, to) = match what {
            Act::Faded(id) => match self.st.groups.iter_mut().find(|g| g.id == *id) {
                Some(g) => (&mut g.faded, 5, 95),
                None => return,
            },
            _ => (&mut self.st.opacity, 40, 100),
        };
        let v = from + ((x - r.x) * (to - from) / r.w.max(1)).clamp(0, to - from);
        if v as u32 != *value {
            *value = v as u32;
            self.paint_all();
        }
    }
    /// Returns true when the folder dialog should open.
    fn act(&mut self, act: Act, x: i32) -> bool {
        self.end_edit(true);
        match act {
            Act::Open(s) => {
                if let Some(p) = &mut self.panel {
                    (p.page.section, p.page.scroll) = (s, 0);
                }
            }
            Act::Close => {
                if let Some(p) = self.panel.take() {
                    unsafe {
                        let _ = DestroyWindow(p.hwnd);
                    }
                }
                self.wake();
            }
            Act::Style(s) => {
                self.st.style = s;
                self.restyle();
            }
            Act::Accent(s) => {
                self.st.accent = s;
                self.restyle();
            }
            Act::Wallpaper(s) => {
                self.st.wallpaper = s;
                self.restyle();
            }
            Act::Scene(s) => {
                self.st.scene = s;
                self.restyle();
            }
            Act::IconSize(n) => {
                self.st.icon_size = n;
                self.asked.clear(); // old icons stay visible until the new ones arrive
                self.ask_icons();
                self.restyle();
            }
            Act::UiSize(n) => {
                self.st.ui_size = n;
                self.save();
                self.rebuild();
                self.asked.clear();
                self.ask_icons();
                self.fit_panel(None);
            }
            Act::Opacity | Act::Faded(_) => {
                if let Some(p) = &mut self.panel {
                    p.sliding = Some(act);
                }
                self.slide(x);
            }
            Act::Toggle(t) => {
                let st = &mut self.st;
                match t {
                    Toggle::HideOnDouble => st.hide_on_double ^= true,
                    Toggle::DrawFences => st.draw_fences ^= true,
                    Toggle::Peek => st.peek ^= true,
                    Toggle::Snap => st.snap ^= true,
                    Toggle::SnapSize => st.snap_size ^= true,
                    Toggle::Grid => st.grid ^= true,
                    Toggle::OneClick => st.one_click ^= true,
                    Toggle::Autostart => autostart::set(!autostart::on()),
                    Toggle::AutoUpdate => st.auto_update ^= true,
                    Toggle::Replace => {
                        st.replace_icons ^= true;
                        self.native_icons();
                    }
                }
                self.save();
            }
            Act::GridSize(n) => {
                self.st.grid_size = n;
                self.save();
            }
            Act::AlignAll => {
                for k in 0..self.st.fences.len() {
                    let f = &self.st.fences[k];
                    let s = self.screen_at(f.x + f.w / 2, f.y + 8);
                    let step = view::px(self.st.grid_size as f32, s.scale);
                    let f = &mut self.st.fences[k];
                    let (r, b) = (to_grid(f.x + f.w, s.work.0, step), to_grid(f.y + f.h, s.work.1, step));
                    (f.x, f.y) = (to_grid(f.x, s.work.0, step), to_grid(f.y, s.work.1, step));
                    (f.w, f.h) = ((r - f.x).max(view::px(150., s.scale)), (b - f.y).max(view::px(60., s.scale)));
                }
                self.save();
                self.paint_all();
            }
            Act::AddFolder => return true,
            Act::OpenPath(d) => shell::open(&d),
            Act::RemoveFolder(d) => {
                self.st.drop_tabs(|t| t.folder.as_ref() == Some(&d));
                self.save();
                self.sync();
            }
            Act::EditTab(_) | Act::EditWords(_) | Act::GroupName(_) | Act::GroupHex(_) => self.start_edit(act),
            Act::Group(id) => {
                if let Some(p) = &mut self.panel {
                    p.page.group = id;
                }
            }
            Act::NewGroup => {
                let id = self.st.add_group();
                if let Some(p) = &mut self.panel {
                    p.page.group = id;
                }
                self.save();
                self.start_edit(Act::GroupName(id));
            }
            Act::RemoveGroup(id) => {
                self.st.remove_group(id);
                if let Some(p) = &mut self.panel {
                    p.page.group = 0;
                }
                self.save();
                self.paint_all();
            }
            Act::GroupColor(id, _) | Act::GroupIdle(id, _) => {
                if let Some(g) = self.st.groups.iter_mut().find(|g| g.id == id) {
                    match act {
                        Act::GroupColor(_, c) => g.color = c,
                        Act::GroupIdle(_, i) => g.idle = i,
                        _ => {}
                    }
                }
                self.save();
                self.paint_all();
            }
            Act::Assign(fence, group) => self.assign(fence, group),
            Act::RollGroup(id, rolled) => {
                self.st.fences.iter_mut().filter(|f| f.group == id).for_each(|f| f.rolled = rolled);
                self.wins.iter_mut().for_each(|w| w.look.peek = false);
                self.save();
                self.paint_all();
            }
            Act::RuleUp(k) => {
                if k > 0 && k < self.st.rules.len() {
                    self.st.rules.swap(k, k - 1);
                    self.save();
                }
            }
            Act::RemoveRule(k) => {
                if k < self.st.rules.len() {
                    self.st.rules.remove(k);
                    self.save();
                }
            }
            Act::AddRule => {
                self.st.rules.push(Rule { tab: "new".into(), ..Default::default() });
                self.start_edit(Act::EditWords(self.st.rules.len() - 1));
            }
            Act::Plugin(id) => self.toggle_plugin(&id),
            Act::PluginFolder => {
                let d = self.plugin_dir();
                if let Err(e) = std::fs::create_dir_all(&d) {
                    eprintln!("could not create {}: {e}", d.display());
                }
                shell::open(&d.to_string_lossy());
            }
            Act::Reload => self.load_plugins(),
            Act::CheckUpdates => self.check_updates(true),
            Act::Update => self.install_update(),
            Act::Restart => self.restart(),
            Act::Busy => {}
        }
        self.panel_paint();
        false
    }
    fn key(&mut self, vk: VIRTUAL_KEY) -> Option<(Act, i32)> {
        let editing = self.panel.as_ref()?.page.edit.is_some();
        let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        match vk {
            VK_ESCAPE if editing => self.end_edit(false),
            VK_ESCAPE => return Some((Act::Close, 0)),
            VK_RETURN if editing => self.end_edit(true),
            VK_TAB => {
                self.end_edit(true);
                let p = self.panel.as_mut()?;
                let n = p.hits.len().max(1);
                p.page.focus = Some(match p.page.focus {
                    None => 0,
                    Some(k) if back => (k + n - 1) % n,
                    Some(k) => (k + 1) % n,
                });
                // Bring an off-screen control into view, one page at a time.
                for _ in 0..8 {
                    self.panel_paint();
                    let p = self.panel.as_mut()?;
                    let k = p.page.focus?;
                    if p.hits.get(k).is_none_or(|(r, _)| r.h > 0) || p.max == 0 {
                        break;
                    }
                    let step = view::px(300., p.scale);
                    let next = if p.page.scroll >= p.max { 0 } else { (p.page.scroll + step).min(p.max) };
                    p.page.scroll = next;
                }
            }
            VK_RETURN | VK_SPACE if !editing => {
                let p = self.panel.as_ref()?;
                let (r, a) = p.hits.get(p.page.focus?)?;
                return Some((a.clone(), r.x + r.w / 2));
            }
            VK_LEFT | VK_RIGHT if !editing => {
                let p = self.panel.as_ref()?;
                let what = p.hits.get(p.page.focus?)?.1.clone();
                if matches!(what, Act::Opacity | Act::Faded(_)) {
                    let d = if vk == VK_LEFT { -5 } else { 5 };
                    if let Act::Faded(id) = what {
                        if let Some(g) = self.st.groups.iter_mut().find(|g| g.id == id) {
                            g.faded = (g.faded as i32 + d).clamp(5, 95) as u32;
                        }
                    } else {
                        self.st.opacity = (self.st.opacity as i32 + d).clamp(40, 100) as u32;
                    }
                    self.save();
                    self.paint_all();
                }
            }
            _ => return None,
        }
        self.panel_paint();
        None
    }
}

fn run(act: Act, x: i32) {
    if with(|a| a.act(act, x)) == Some(true) {
        ask_portal(None);
    }
}

pub unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    #[cfg(debug_assertions)]
    if real_input(msg) {
        return LRESULT(0);
    }
    let at = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let find = |a: &App| a.panel.as_ref().and_then(|p| p.hits.iter().rev().find(|(r, _)| r.has(at.0, at.1)).map(|(_, a)| a.clone()));
    match msg {
        WM_NCHITTEST => {
            let mut p = POINT { x: at.0, y: at.1 };
            let caption = with(|a| {
                unsafe {
                    let _ = ScreenToClient(h, &mut p);
                }
                a.panel.as_ref().is_some_and(|q| p.y < view::px(settings::BAR, q.scale) && !q.hits.iter().any(|(r, _)| r.has(p.x, p.y)))
            });
            return LRESULT(if caption == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(h);
            }
            with(|a| {
                if let Some(p) = &mut a.panel {
                    p.page.focus = None;
                }
            });
            match with(|a| find(a)).flatten() {
                Some(act) => run(act, at.0),
                None => {
                    with(|a| {
                        a.end_edit(true);
                        a.panel_paint();
                    });
                }
            }
        }
        WM_MOUSEMOVE => {
            with(|a| {
                let hot = find(a);
                let Some(p) = &mut a.panel else { return };
                if p.sliding.is_some() {
                    a.slide(at.0);
                    a.panel_paint();
                } else if p.page.hot != hot {
                    p.page.hot = hot;
                    a.panel_paint();
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                }
            });
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            with(|a| {
                if let Some(p) = &mut a.panel
                    && p.sliding.take().is_some()
                {
                    a.save();
                }
            });
        }
        WM_MOUSELEAVE => {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    p.page.hot = None;
                }
                a.panel_paint();
            });
        }
        WM_MOUSEWHEEL => {
            with(|a| {
                if let Some(p) = &mut a.panel {
                    let step = (w.0 >> 16) as i16 as f32 / 120. * 60. * p.scale;
                    p.page.scroll = (p.page.scroll - step as i32).clamp(0, p.max);
                }
                a.panel_paint();
            });
        }
        WM_KEYDOWN => {
            if let Some(Some((act, x))) = with(|a| a.key(VIRTUAL_KEY(w.0 as u16))) {
                run(act, x);
                // A slider moved with the keyboard must not keep following the mouse.
                with(|a| {
                    if let Some(p) = &mut a.panel {
                        p.sliding = None;
                    }
                });
            }
        }
        WM_CHAR => {
            with(|a| {
                if let Some((_, t)) = a.panel.as_mut().and_then(|p| p.page.edit.as_mut()) {
                    match char::from_u32(w.0 as u32) {
                        Some('\u{8}') => {
                            t.pop();
                        }
                        Some(c) if !c.is_control() && t.chars().count() < 500 => t.push(c),
                        _ => return,
                    }
                    a.panel_paint();
                }
            });
        }
        WM_CLOSE => run(Act::Close, 0),
        WM_DPICHANGED => {
            with(|a| {
                a.fit_panel(Some((w.0 & 0xffff) as f32 / 96.));
                a.panel_paint();
            });
        }
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    LRESULT(0)
}

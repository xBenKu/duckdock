//! What the settings window looks like and what each part does. No Windows code here.
use crate::canvas::{Canvas, Fonts, Rect, Rgb};
use crate::model::*;
use crate::plugins::{Manifest, Usage};
use crate::view::{self, Metrics, px};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Section {
    Appearance,
    Behaviour,
    Groups,
    Folders,
    Rules,
    Plugins,
}
pub const SECTIONS: [Section; 6] = [Section::Appearance, Section::Behaviour, Section::Groups, Section::Folders, Section::Rules, Section::Plugins];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Toggle {
    HideOnDouble,
    DrawFences,
    Peek,
    Snap,
    SnapSize,
    Grid,
    OneClick,
    Autostart,
    AutoUpdate,
    Replace,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Open(Section),
    Close,
    Style(IconStyle),
    Accent(Accent),
    IconSize(u32),
    UiSize(u32),
    Opacity,
    Wallpaper(Wallpaper),
    Scene(Scene),
    Toggle(Toggle),
    GridSize(u32),
    AlignAll,
    AddFolder,
    OpenPath(String),
    RemoveFolder(String),
    EditTab(usize),
    EditWords(usize),
    RuleUp(usize),
    RemoveRule(usize),
    AddRule,
    Plugin(String),
    PluginFolder,
    Reload,
    CheckUpdates,
    Update,
    Restart,
    Busy,
    Group(u32),
    NewGroup,
    RemoveGroup(u32),
    GroupName(u32),
    GroupColor(u32, Option<Rgb>),
    GroupHex(u32),
    GroupIdle(u32, Idle),
    Faded(u32),
    Assign(u32, u32),
    RollGroup(u32, bool),
}
/// What the update button does next.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Check,
    Busy,
    Install,
    Restart,
}
pub struct Info<'a> {
    pub st: &'a State,
    pub autostart: bool,
    pub preview: &'a [view::Label<'a>],
    pub plugins: &'a [Manifest],
    pub problems: &'a [String],
    pub running: &'a dyn Fn(&str) -> bool,
    pub usage: &'a dyn Fn(&str) -> Option<Usage>,
    /// DUCKDOCK itself.
    pub own: Option<Usage>,
    /// What the last update check found.
    pub update: &'a str,
    pub step: Step,
}
#[derive(Clone)]
pub struct Page {
    pub section: Section,
    pub hot: Option<Act>,
    /// Chosen with the Tab key.
    pub focus: Option<usize>,
    pub edit: Option<(Act, String)>,
    pub scroll: i32,
    /// The group being edited.
    pub group: u32,
}
pub struct Drawn {
    pub canvas: Canvas,
    pub hits: Vec<(Rect, Act)>,
    pub max_scroll: i32,
}
/// On top of the scaling of the monitor, which is followed by itself.
const UI_SIZES: [u32; 6] = [80, 90, 100, 115, 130, 150];
pub const SIZE: (f32, f32) = (900., 620.);
pub const BAR: f32 = 40.;

struct Ui<'a> {
    c: Canvas,
    f: &'a mut Fonts,
    s: f32,
    t: Theme,
    page: &'a Page,
    hits: Vec<(Rect, Act)>,
}
impl Ui<'_> {
    fn p(&self, v: f32) -> i32 {
        px(v, self.s)
    }
    fn text(&mut self, x: i32, y: i32, s: &str, size: f32, c: Rgb, max: i32) -> i32 {
        let size = size * self.s;
        let s = self.f.fit(s, size, max);
        self.c.text(self.f, x, y, &s, size, c)
    }
    /// Remembers a clickable area. Returns (pointed at, chosen with the keyboard).
    fn hit(&mut self, r: Rect, a: Act) -> bool {
        // Only the visible part can be clicked.
        let k = self.c.clip;
        let (x, y) = (r.x.max(k.x), r.y.max(k.y));
        let v = Rect::new(x, y, (r.x + r.w).min(k.x + k.w) - x, (r.y + r.h).min(k.y + k.h) - y);
        let hot = self.page.hot.as_ref() == Some(&a);
        self.hits.push((v, a));
        if self.page.focus == Some(self.hits.len() - 1) {
            let m = self.p(3.);
            let (c, t) = (self.t.title, self.p(1.).max(1));
            self.c.border(Rect::new(r.x - m, r.y - m, r.w + 2 * m, r.h + 2 * m), c, t, false);
        }
        hot
    }
    /// Returns the x after the button.
    fn button(&mut self, x: i32, y: i32, label: &str, on: bool, a: Act) -> i32 {
        let w = self.f.width(label, 18. * self.s) + self.p(26.);
        let r = Rect::new(x, y, w, self.p(32.));
        let hot = self.hit(r, a);
        let t = self.p(1.).max(1);
        if on {
            self.c.fill(r, self.t.green, 255);
        } else {
            self.c.border(r, if hot { self.t.green } else { self.t.line }, t, true);
        }
        let ink = if on { self.t.panel } else if hot { self.t.green } else { self.t.text };
        self.text(x + self.p(13.), y + self.p(6.), label, 18., ink, w);
        x + w + self.p(8.)
    }
    fn line(&mut self, x: i32, y: i32, w: i32) {
        let t = self.p(1.).max(1);
        self.c.hline(x, y, w, self.t.dim, t, true);
    }
    fn check(&mut self, x: i32, y: i32, on: bool) {
        let n = self.p(18.);
        let t = self.p(1.).max(1);
        self.c.border(Rect::new(x, y, n, n), if on { self.t.green } else { self.t.line }, t, false);
        if on {
            let m = self.p(4.);
            self.c.fill(Rect::new(x + m, y + m, n - 2 * m, n - 2 * m), self.t.green, 255);
        }
    }
    fn slider(&mut self, x: i32, y: i32, v: u32, (from, to): (u32, u32), a: Act) {
        let p = |v| px(v, self.s);
        let r = Rect::new(x, y, p(260.), p(32.));
        let (mid, k) = (y + p(13.), (v.clamp(from, to) - from) as i32 * p(260.) / (to - from) as i32);
        let (low, knob, bar, label) = (p(6.), Rect::new(x + k - p(5.), y + p(6.), p(10.), p(20.)), self.t.lit, p(18.));
        self.hit(r, a);
        self.c.fill(Rect::new(x, mid, r.w, low), bar, 255);
        self.c.fill(Rect::new(x, mid, k, low), self.t.green, 255);
        self.c.fill(knob, self.t.green, 255);
        self.text(x + r.w + label, y + low, &format!("{v}%"), 18., self.t.muted, r.w);
    }
    fn field(&mut self, r: Rect, value: &str, hint: &str, a: Act) {
        let edit = self.page.edit.as_ref().filter(|(e, _)| *e == a).map(|(_, t)| t.clone());
        let hot = self.hit(r, a);
        let t = self.p(1.).max(1);
        let y = r.y + self.p(5.);
        let room = r.w - self.p(24.);
        if let Some(e) = edit {
            self.c.fill(r, self.t.lit, 255);
            // Show the end of the text, where typing happens.
            let mut tail = e.as_str();
            while self.f.width(tail, 18. * self.s) > room {
                tail = &tail[tail.chars().next().map_or(0, char::len_utf8)..];
            }
            let w = self.text(r.x + self.p(8.), y, tail, 18., self.t.green, room + 1);
            self.c.fill(Rect::new(r.x + self.p(9.) + w, r.y + self.p(5.), self.p(8.), r.h - self.p(10.)), self.t.green, 255);
        } else {
            self.c.border(r, if hot { self.t.green } else { self.t.dim }, t, true);
            let (s, c) = if value.is_empty() { (hint, self.t.muted) } else { (value, self.t.text) };
            self.text(r.x + self.p(8.), y, s, 18., c, room);
        }
    }
}

fn usage_text(v: Usage) -> String {
    let cpu = match v.cpu {
        c if c < 0.005 => "<0.01".into(),
        c if c < 1. => format!("{c:.2}"),
        c => format!("{c:.1}"),
    };
    format!("{}: {cpu}% CPU, {:.0} MB", v.word(), v.mb)
}

pub fn draw(i: &Info, page: &Page, s: f32, f: &mut Fonts) -> Drawn {
    let (w, h) = (px(SIZE.0, s), px(SIZE.1, s));
    let mut u = Ui { c: Canvas::new(w, h), f, s, t: i.st.accent.theme(), page, hits: vec![] };
    let p = |v| px(v, s);
    let (green, text, muted, title, warn) = (u.t.green, u.t.text, u.t.muted, u.t.title, u.t.warn);
    u.c.fill(Rect::new(0, 0, w, h), u.t.panel, 255);

    // title bar and sections
    let bar = p(BAR);
    u.c.duck(p(13.), p(10.), p(20.), green);
    u.text(p(42.), p(10.), "DUCKDOCK settings", 19., muted, w);
    let x = Rect::new(w - p(40.), p(6.), p(28.), p(28.));
    let hot = u.hit(x, Act::Close);
    for k in 0..p(11.) {
        for d in 0..p(2.) {
            let c = if hot { green } else { text };
            u.c.dot(x.x + p(8.) + k + d, x.y + p(8.) + k, c, 255);
            u.c.dot(x.x + p(19.) - k + d, x.y + p(8.) + k, c, 255);
        }
    }
    u.line(0, bar, w);
    let nav = p(170.);
    for (k, sec) in SECTIONS.into_iter().enumerate() {
        let r = Rect::new(p(1.), bar + p(18.) + k as i32 * p(36.), nav - p(1.), p(36.));
        let hot = u.hit(r, Act::Open(sec));
        let on = page.section == sec;
        if on {
            u.c.fill(r, green, 255);
        }
        let ink = if on { u.t.panel } else if hot { title } else { muted };
        u.text(r.x + p(20.), r.y + p(8.), &format!("{sec:?}"), 20., ink, r.w);
    }
    for y in 0..(h - bar) {
        if y / (3 * p(1.).max(1)) % 2 == 0 {
            let c = u.t.dim;
            u.c.dot(nav, bar + y, c, 255);
        }
    }

    // page
    let body = Rect::new(nav + p(1.), bar + p(1.), w - nav - p(2.), h - bar - p(2.));
    u.c.clip = body;
    let (l, pw) = (body.x + p(26.), body.w - p(52.));
    let top = body.y + p(20.) - page.scroll;
    u.text(l, top, &format!("{:?}", page.section), 28., title, pw);
    let mut y = top + p(48.);
    let ctl = l + p(170.);
    let row = |u: &mut Ui, y: i32, label: &str| {
        u.line(l, y, pw);
        u.text(l, y + p(17.), label, 18., text, p(165.));
        y + p(11.)
    };
    match page.section {
        Section::Appearance => {
            let m = Metrics { s, icon: i.st.icon_size as f32, alpha: 255 };
            let (cw, ch) = m.cell();
            u.c.border(Rect::new(l, y, pw, ch + p(16.)), u.t.dim, p(1.).max(1), true);
            for (k, it) in i.preview.iter().enumerate() {
                let r = Rect::new(l + p(8.) + k as i32 * cw, y + p(8.), cw, ch);
                if r.x + cw < l + pw {
                    view::cell(&mut u.c, u.f, r, it, false, m, text);
                }
            }
            y += ch + p(30.);
            let b = row(&mut u, y, "Icon style");
            let mut x = ctl;
            for (n, v) in [("Original", IconStyle::Original), ("Pixel", IconStyle::Pixel), ("Phosphor", IconStyle::Phosphor)] {
                x = u.button(x, b, n, i.st.style == v, Act::Style(v));
            }
            y += p(54.);
            let b = row(&mut u, y, "Icon size");
            let mut x = ctl;
            for v in [16, 24, 32, 48, 64] {
                x = u.button(x, b, &format!("{v} px"), i.st.icon_size == v, Act::IconSize(v));
            }
            y += p(54.);
            let b = row(&mut u, y, "Interface size");
            let mut x = ctl;
            for v in UI_SIZES {
                x = u.button(x, b, &format!("{v}%"), i.st.ui_size == v, Act::UiSize(v));
            }
            y += p(54.);
            let b = row(&mut u, y, "Accent");
            let mut x = ctl;
            for (n, v) in ACCENTS {
                x = u.button(x, b, n, i.st.accent == v, Act::Accent(v));
            }
            y += p(54.);
            let b = row(&mut u, y, "Fence opacity");
            u.slider(ctl, b, i.st.opacity, (40, 100), Act::Opacity);
            y += p(54.);
            let b = row(&mut u, y, "Wallpaper");
            let mut x = ctl;
            for (n, v) in [("Animated", Wallpaper::Animated), ("Still", Wallpaper::Still), ("Off", Wallpaper::Off)] {
                x = u.button(x, b, n, i.st.wallpaper == v, Act::Wallpaper(v));
            }
            y += p(54.);
            let b = row(&mut u, y, "Picture");
            let mut x = ctl;
            for (n, v) in SCENES {
                x = u.button(x, b, n, i.st.scene == v, Act::Scene(v));
            }
            y += p(54.);
        }
        Section::Behaviour => {
            let st = i.st;
            for (label, on, t) in [
                ("Snap fences to each other and to screen edges", st.snap, Toggle::Snap),
                ("Match the size of other fences when resizing", st.snap_size, Toggle::SnapSize),
                ("Snap fences to a grid when moving and resizing", st.grid, Toggle::Grid),
                ("Double-click the desktop to hide all fences", st.hide_on_double, Toggle::HideOnDouble),
                ("Draw new fences on the empty desktop", st.draw_fences, Toggle::DrawFences),
                ("Point at a rolled-up fence to open it", st.peek, Toggle::Peek),
                ("Open items with one click", st.one_click, Toggle::OneClick),
                ("Replace the normal Windows icons", st.replace_icons, Toggle::Replace),
                ("Start with Windows", i.autostart, Toggle::Autostart),
                ("Install updates from GitHub automatically", st.auto_update, Toggle::AutoUpdate),
            ] {
                u.line(l, y, pw);
                let hot = u.hit(Rect::new(l, y + p(2.), pw, p(40.)), Act::Toggle(t));
                u.check(l + p(2.), y + p(12.), on);
                u.text(l + p(34.), y + p(12.), label, 18., if hot { green } else { text }, pw);
                y += p(44.);
                if t == Toggle::Grid && on {
                    let mut x = l + p(34.);
                    for v in [8, 16, 32, 64] {
                        x = u.button(x, y, &format!("{v} px"), st.grid_size == v, Act::GridSize(v));
                    }
                    u.button(x + p(10.), y, "Line up all fences now", false, Act::AlignAll);
                    y += p(44.);
                }
            }
            u.line(l, y, pw);
            let (label, act) = match i.step {
                Step::Check => ("Check for updates now", Act::CheckUpdates),
                Step::Busy => ("Working…", Act::Busy),
                Step::Install => ("Update and restart", Act::Update),
                Step::Restart => ("Restart into the new version", Act::Update),
            };
            let x = u.button(l, y + p(12.), label, act == Act::Update, act);
            if i.step != Step::Restart {
                u.button(x, y + p(12.), "Restart DUCKDOCK", false, Act::Restart);
            }
            u.text(l, y + p(54.), &format!("Version {}. {}", crate::updater::VERSION, i.update), 18., muted, pw);
            y += p(88.);
        }
        Section::Groups => {
            let g = i.st.group(page.group).clone();
            let mut x = l;
            for o in &i.st.groups {
                let w = u.f.width(&o.name, 18. * s) + p(34.);
                if x + w > l + pw {
                    (x, y) = (l, y + p(40.));
                }
                x = u.button(x, y, &o.name, o.id == g.id, Act::Group(o.id));
            }
            if x + p(130.) > l + pw {
                (x, y) = (l, y + p(40.));
            }
            u.button(x, y, "+ New group", false, Act::NewGroup);
            y += p(50.);
            let b = row(&mut u, y, "Name");
            u.field(Rect::new(ctl, b, p(200.), p(32.)), &g.name, "name", Act::GroupName(g.id));
            if g.id != 0 {
                u.button(ctl + p(212.), b, "Remove group", false, Act::RemoveGroup(g.id));
            }
            y += p(54.);
            let b = row(&mut u, y, "Colour");
            let mut x = u.button(ctl, b, "Accent", g.color.is_none(), Act::GroupColor(g.id, None));
            for c in SWATCHES {
                let r = Rect::new(x, b + p(2.), p(28.), p(28.));
                u.hit(r, Act::GroupColor(g.id, Some(c)));
                u.c.fill(Rect::new(r.x + p(4.), r.y + p(4.), r.w - p(8.), r.h - p(8.)), c, 255);
                if g.color == Some(c) {
                    u.c.border(r, title, p(2.), false);
                }
                x += p(32.);
            }
            let shown = g.color.map(hex).unwrap_or_default();
            u.field(Rect::new(x + p(6.), b, p(100.), p(32.)), &shown, "#rrggbb", Act::GroupHex(g.id));
            y += p(54.);
            let b = row(&mut u, y, "Not pointed at");
            let mut x = ctl;
            for (n, v) in [("Stay visible", Idle::Stay), ("Fade", Idle::Fade), ("Disappear", Idle::Hide)] {
                x = u.button(x, b, n, g.idle == v, Act::GroupIdle(g.id, v));
            }
            y += p(54.);
            if g.idle == Idle::Fade {
                let b = row(&mut u, y, "Faded to");
                u.slider(ctl, b, g.faded, (5, 95), Act::Faded(g.id));
                y += p(54.);
            }
            let b = row(&mut u, y, "Fences");
            let x = u.button(ctl, b, "Roll up all", false, Act::RollGroup(g.id, true));
            u.button(x, b, "Unroll all", false, Act::RollGroup(g.id, false));
            y += p(52.);
            for f in &i.st.fences {
                let mine = f.group == g.id;
                let names: Vec<_> = (0..f.tabs.len()).map(|k| view::title(f, k)).collect();
                // Unticking sends a fence back to the default group.
                let hot = u.hit(Rect::new(l, y, pw, p(30.)), Act::Assign(f.id, if mine { 0 } else { g.id }));
                u.check(l + p(2.), y + p(6.), mine);
                u.text(l + p(34.), y + p(6.), &names.join("  "), 18., if hot { green } else { text }, pw - p(200.));
                if !mine {
                    let o = i.st.group(f.group);
                    let c = o.color.map_or(muted, |c| c);
                    let w = u.f.width(&o.name, 16. * s);
                    u.text(l + pw - w, y + p(7.), &o.name, 16., c, pw);
                }
                y += p(32.);
            }
            y += p(12.);
        }
        Section::Folders => {
            u.text(l, y, "A portal is a fence tab that shows a real folder.", 18., muted, pw);
            y += p(34.);
            for (tab, dir) in i.st.portals() {
                u.line(l, y, pw);
                u.text(l, y + p(8.), &tab.name, 19., green, pw - p(210.));
                u.text(l, y + p(29.), dir, 16., muted, pw - p(210.));
                let x = u.button(l + pw - p(192.), y + p(11.), "Open", false, Act::OpenPath(dir.into()));
                u.button(x, y + p(11.), "Remove", false, Act::RemoveFolder(dir.into()));
                y += p(56.);
            }
            u.line(l, y, pw);
            u.button(l, y + p(14.), "Add a folder…", false, Act::AddFolder);
            y += p(60.);
        }
        Section::Rules => {
            for n in ["New desktop items go to the first rule that matches.", "Write a word from the name, .pdf for a type, or in:steam for the program's location."] {
                u.text(l, y, n, 18., muted, pw);
                y += p(22.);
            }
            y += p(12.);
            for (k, r) in i.st.rules.iter().enumerate() {
                let fh = p(30.);
                u.field(Rect::new(l, y, p(120.), fh), &r.tab, "tab name", Act::EditTab(k));
                u.field(Rect::new(l + p(128.), y, pw - p(204.), fh), &r.words(), "words, separated by commas", Act::EditWords(k));
                for (x, up) in [(l + pw - p(68.), true), (l + pw - p(34.), false)] {
                    if up && k == 0 {
                        continue;
                    }
                    let b = Rect::new(x, y, fh, fh);
                    let hot = u.hit(b, if up { Act::RuleUp(k) } else { Act::RemoveRule(k) });
                    let c = if hot { green } else { muted };
                    let m = p(6.);
                    for d in -m..=m {
                        for t in 0..p(2.) {
                            let y = b.y + fh / 2;
                            u.c.dot(b.x + fh / 2 + d, if up { y - p(3.) + d.abs() + t } else { y + d + t }, c, 255);
                            if !up {
                                u.c.dot(b.x + fh / 2 + d, y - d + t, c, 255);
                            }
                        }
                    }
                }
                y += p(38.);
            }
            u.button(l, y + p(6.), "Add a rule", false, Act::AddRule);
            y += p(48.);
            u.text(l, y, &format!("Everything else goes to /{}.", i.st.fallback), 18., muted, pw);
            y += p(30.);
        }
        Section::Plugins => {
            for n in ["Extras that live outside DUCKDOCK. Each one gets its own fence.", "A plugin is a program: turn on only the ones you trust."] {
                u.text(l, y, n, 18., muted, pw);
                y += p(22.);
            }
            y += p(12.);
            if i.plugins.is_empty() && i.problems.is_empty() {
                u.text(l, y, "No plugins yet. Put a plugin's folder into the plugins folder, then reload.", 18., text, pw);
                y += p(36.);
            }
            for m in i.plugins {
                let on = i.st.plugins.contains(&m.id);
                u.line(l, y, pw);
                let hot = u.hit(Rect::new(l, y + p(2.), pw, p(52.)), Act::Plugin(m.id.clone()));
                u.check(l + p(2.), y + p(18.), on);
                u.text(l + p(34.), y + p(8.), &m.name, 19., if hot { green } else { title }, pw - p(260.));
                u.text(l + p(34.), y + p(29.), &m.description, 16., muted, pw - p(260.));
                let (s, c) = match (on, (i.running)(&m.id)) {
                    (false, _) => ("off", muted),
                    (true, true) => ("running", green),
                    (true, false) => ("stopped", warn),
                };
                let sw = u.f.width(s, 16. * u.s);
                u.text(l + pw - sw, y + p(9.), s, 16., c, pw);
                // What it costs: measured while it runs, otherwise what its author says.
                let (cost, c) = match (i.usage)(&m.id).filter(|_| on) {
                    Some(v) => (usage_text(v), if v.word() == "heavy" { warn } else { text }),
                    None if on => ("measuring…".into(), muted),
                    None => (m.cost.clone(), muted),
                };
                let cost = u.f.fit(&cost, 16. * u.s, p(250.));
                let sw = u.f.width(&cost, 16. * u.s);
                u.text(l + pw - sw, y + p(29.), &cost, 16., c, pw);
                y += p(56.);
            }
            for e in i.problems {
                u.line(l, y, pw);
                u.text(l, y + p(10.), e, 16., warn, pw);
                y += p(38.);
            }
            u.line(l, y, pw);
            if let Some(v) = i.own {
                let all = i.plugins.iter().filter_map(|m| (i.usage)(&m.id)).fold(v, |a, b| Usage { cpu: a.cpu + b.cpu, mb: a.mb + b.mb });
                for (name, v) in [("DUCKDOCK itself", v), ("Together with plugins", all)] {
                    u.text(l, y + p(8.), name, 16., muted, pw);
                    let t = usage_text(v).split_once(": ").map(|t| t.1.to_string()).unwrap_or_default();
                    let w = u.f.width(&t, 16. * u.s);
                    u.text(l + pw - w, y + p(8.), &t, 16., muted, pw);
                    y += p(20.);
                }
                u.text(l, y + p(8.), "CPU is the share of the whole processor, averaged over half a minute.", 16., muted, pw);
                y += p(30.);
                u.line(l, y, pw);
            }
            let x = u.button(l, y + p(14.), "Open plugins folder", false, Act::PluginFolder);
            u.button(x, y + p(14.), "Reload", false, Act::Reload);
            y += p(60.);
        }
    }
    let content = y + page.scroll - body.y;
    let max_scroll = (content - body.h).max(0);
    if max_scroll > 0 {
        let bh = body.h * body.h / content;
        let by = body.y + (body.h - bh) * page.scroll.min(max_scroll) / max_scroll;
        u.c.fill(Rect::new(w - p(6.), by, p(3.), bh), u.t.line, 255);
    }
    u.c.no_clip();
    u.c.border(Rect::new(0, 0, w, h), u.t.line, p(1.).max(1), true);
    let Ui { c, mut hits, .. } = u;
    // Scrolled-away parts keep their place, so keyboard order does not change.
    hits.iter_mut().filter(|(r, _)| r.w <= 0 || r.h <= 0).for_each(|(r, _)| *r = Rect::new(-1, -1, 0, 0));
    Drawn { canvas: c, hits, max_scroll }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_page_draws_and_can_be_clicked() {
        let mut f = Fonts::new(None);
        let mut st = State { grid: true, ..State::default() };
        st.fences.push(Fence { id: 1, tabs: vec![Tab { folder: Some("N:\\x".into()), ..Tab::new("x") }], ..Default::default() });
        let plugins = [Manifest { id: "a".into(), name: "A".into(), ..Default::default() }];
        let info = Info { st: &st, autostart: false, preview: &[], plugins: &plugins, problems: &["b: bad".into()], running: &|_| true, usage: &|_| Some(Usage { cpu: 0.01, mb: 8. }), own: Some(Usage { cpu: 4., mb: 34. }), update: "Up to date.", step: Step::Install };
        for s in [1., 1.5] {
            for section in SECTIONS {
                let mut page = Page { section, hot: None, focus: Some(7), edit: None, scroll: 0, group: 0 };
                let d = draw(&info, &page, s, &mut f);
                assert!(d.hits.len() > 7, "{section:?}");
                page.scroll = d.max_scroll;
                let e = draw(&info, &page, s, &mut f);
                assert_eq!(e.hits.len(), d.hits.len());
                assert!(e.hits.last().unwrap().0.h > 0, "{section:?}: the last button must be reachable");
            }
        }
    }
    #[test]
    fn long_text_can_be_edited() {
        let st = State::default();
        let info = Info { st: &st, autostart: false, preview: &[], plugins: &[], problems: &[], running: &|_| false, usage: &|_| None, own: None, update: "", step: Step::Check };
        let page = Page { section: Section::Rules, hot: None, focus: None, edit: Some((Act::EditWords(0), "żółw, ".repeat(60))), scroll: 0, group: 0 };
        draw(&info, &page, 1., &mut Fonts::new(None));
    }
}

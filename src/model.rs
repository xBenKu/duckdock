//! Fences, rules and saved state. No Windows code here.
use crate::canvas::Rgb;
use crate::plugins::Row;
use crate::pond::Colors;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io, path::Path};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    Original,
    Pixel,
    Phosphor,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Green,
    Amber,
    Ice,
    Pink,
    /// Black and white.
    Mono,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Wallpaper {
    Animated,
    Still,
    Off,
}

/// What the wallpaper shows.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    Duck,
    /// The sky with the logo in the middle.
    Logo,
    /// The sky with a small logo at the bottom left.
    Corner,
    /// Only the sky.
    Clean,
}
pub const SCENES: [(&str, Scene); 4] = [("Duck on a pond", Scene::Duck), ("Logo", Scene::Logo), ("Small logo", Scene::Corner), ("Clean", Scene::Clean)];
pub const ACCENTS: [(&str, Accent); 5] = [("Green", Accent::Green), ("Amber", Accent::Amber), ("Ice", Accent::Ice), ("Pink", Accent::Pink), ("Black & white", Accent::Mono)];

const WARN: Rgb = [232, 210, 122];

pub struct Theme {
    pub green: Rgb,
    pub line: Rgb,
    pub title: Rgb,
    pub panel: Rgb,
    pub lit: Rgb,
    pub dim: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub warn: Rgb,
    pub ramp: [Rgb; 5],
}
/// Colours offered for groups. Any other can be typed in.
pub const SWATCHES: [Rgb; 8] =
    [[157, 252, 175], [255, 207, 112], [155, 231, 255], [255, 140, 130], [255, 160, 214], [196, 170, 255], [140, 170, 255], [240, 240, 240]];

impl Theme {
    /// The whole look from a single bright colour.
    pub fn from(c: Rgb) -> Self {
        for (_, a) in ACCENTS {
            if a.theme().green == c {
                return a.theme();
            }
        }
        let mix = |to: f32, k: f32| c.map(|v| (v as f32 + (to - v as f32) * k).round().clamp(0., 255.) as u8);
        Theme {
            green: c,
            line: mix(0., 0.56),
            title: mix(255., 0.35),
            panel: mix(0., 0.92),
            lit: mix(0., 0.79),
            dim: mix(0., 0.7),
            text: mix(206., 0.75),
            muted: mix(140., 0.7),
            warn: WARN,
            ramp: [mix(0., 0.83), mix(0., 0.63), mix(0., 0.3), c, mix(255., 0.65)],
        }
    }
}
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
/// Reads `#9dfcaf`, with or without the `#`.
pub fn from_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// What fences do while the mouse is elsewhere.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Idle {
    #[default]
    Stay,
    Fade,
    Hide,
}
/// Every fence is in one group. Group 0 always exists.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Group {
    pub id: u32,
    pub name: String,
    /// None follows the accent colour.
    pub color: Option<Rgb>,
    pub idle: Idle,
    /// Percent of visibility left when faded. 0 means not set yet.
    pub faded: u32,
}

impl Accent {
    pub fn theme(self) -> Theme {
        match self {
            Accent::Green => Theme {
                green: [157, 252, 175],
                line: [58, 113, 78],
                title: [184, 246, 198],
                panel: [11, 22, 15],
                lit: [24, 56, 35],
                dim: [40, 73, 51],
                text: [192, 216, 200],
                muted: [130, 165, 142],
                warn: WARN,
                ramp: [[16, 42, 26], [43, 94, 60], [92, 178, 116], [157, 252, 175], [222, 255, 229]],
            },
            Accent::Amber => Theme {
                green: [255, 207, 112],
                line: [122, 90, 36],
                title: [255, 227, 168],
                panel: [22, 17, 9],
                lit: [58, 43, 18],
                dim: [76, 59, 30],
                text: [222, 208, 180],
                muted: [168, 148, 112],
                warn: [255, 150, 110], // yellow would not stand out here
                ramp: [[46, 32, 10], [104, 74, 26], [188, 140, 58], [255, 207, 112], [255, 240, 208]],
            },
            Accent::Ice => Theme {
                green: [155, 231, 255],
                line: [53, 107, 128],
                title: [200, 242, 255],
                panel: [9, 18, 23],
                lit: [20, 47, 60],
                dim: [32, 65, 78],
                text: [190, 211, 219],
                muted: [124, 155, 167],
                warn: WARN,
                ramp: [[12, 36, 48], [34, 82, 102], [78, 156, 186], [155, 231, 255], [224, 248, 255]],
            },
            Accent::Pink => Theme {
                green: [255, 160, 214],
                line: [128, 62, 102],
                title: [255, 206, 234],
                panel: [23, 11, 18],
                lit: [62, 26, 48],
                dim: [80, 40, 64],
                text: [224, 198, 212],
                muted: [172, 130, 153],
                warn: WARN,
                ramp: [[48, 16, 36], [108, 46, 82], [190, 96, 150], [255, 160, 214], [255, 230, 244]],
            },
            Accent::Mono => Theme {
                green: [240, 240, 240],
                line: [100, 100, 100],
                title: [255, 255, 255],
                panel: [14, 14, 14],
                lit: [46, 46, 46],
                dim: [62, 62, 62],
                text: [205, 205, 205],
                muted: [145, 145, 145],
                warn: [255, 255, 255],
                ramp: [[34, 34, 34], [86, 86, 86], [154, 154, 154], [214, 214, 214], [255, 255, 255]],
            },
        }
    }
    pub fn pond(self) -> Colors {
        let bg = [0, 0, 0];
        match self {
            Accent::Green => Colors { bg, far: [14, 34, 22], wave: [27, 64, 41], duck: [98, 176, 118], shade: [52, 102, 66] },
            Accent::Amber => Colors { bg, far: [38, 27, 11], wave: [70, 51, 21], duck: [190, 143, 66], shade: [108, 80, 35] },
            Accent::Ice => Colors { bg, far: [12, 30, 38], wave: [23, 57, 72], duck: [86, 160, 188], shade: [46, 92, 110] },
            Accent::Pink => Colors { bg, far: [38, 15, 29], wave: [72, 31, 56], duck: [192, 104, 155], shade: [110, 57, 88] },
            Accent::Mono => Colors { bg, far: [28, 28, 28], wave: [54, 54, 54], duck: [160, 160, 160], shade: [90, 90, 90] },
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Tab {
    pub name: String,
    #[serde(default)]
    pub list: bool,
    #[serde(default)]
    pub items: Vec<String>,
    /// Set for a portal: the tab shows this folder and `items` is refilled from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The folder inside the portal that is open now. None is the portal's own folder.
    #[serde(skip)]
    pub at: Option<String>,
    /// Set for a plugin: the tab shows `rows` from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(skip)]
    pub rows: Vec<Row>,
    /// Shown while there is nothing else to show.
    #[serde(skip)]
    pub note: String,
}
impl Tab {
    /// The folder a portal shows at the moment.
    pub fn dir(&self) -> Option<&str> {
        self.at.as_deref().or(self.folder.as_deref())
    }
    /// Open a folder inside the portal. Anything outside of it is refused.
    pub fn enter(&mut self, dir: &str) -> bool {
        let Some(root) = &self.folder else { return false };
        let (a, b) = (root.trim_end_matches('\\').to_lowercase(), dir.trim_end_matches('\\').to_lowercase());
        if a == b {
            self.at = None;
        } else if b.starts_with(&(a + "\\")) {
            self.at = Some(dir.trim_end_matches('\\').into());
        } else {
            return false;
        }
        true
    }
    /// One folder up, never above the portal's own. Returns the folder that was left.
    pub fn up(&mut self) -> Option<String> {
        let left = self.at.clone()?;
        let parent = left.rsplit_once('\\')?.0.to_string();
        // "C:" alone would mean something else than "C:\".
        let parent = if parent.ends_with(':') { parent + "\\" } else { parent };
        self.enter(&parent).then_some(left)
    }
    /// An ordinary tab, which holds icons from the desktop.
    pub fn plain(&self) -> bool {
        self.folder.is_none() && self.plugin.is_none()
    }
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), ..Default::default() }
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Fence {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub rolled: bool,
    #[serde(default)]
    pub cur: usize,
    #[serde(default)]
    pub group: u32,
    /// A note, such as an update: never saved.
    #[serde(skip)]
    pub note: bool,
    pub tabs: Vec<Tab>,
}
impl Fence {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.cur]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.cur]
    }
}

/// A desktop item as the rules see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub path: String,
    pub name: String,
    pub ext: String,
    /// Shortcut target or link address, lower case.
    pub target: String,
    /// Bytes. None for folders and things that are not files.
    pub size: Option<u64>,
    /// When it last changed, as `2026-12-21  16:04`.
    pub when: String,
}

/// Popular programs and games, used once: to sort the desktop on the first start.
struct Known(Vec<(String, bool, String)>);
impl Known {
    fn load() -> Self {
        let all: std::collections::BTreeMap<String, Vec<String>> = serde_json::from_str(include_str!("../assets/programs.json")).expect("bundled list");
        Self(all.iter().flat_map(|(tab, names)| names.iter().map(move |n| (Self::plain(n), n.starts_with('='), tab.clone()))).collect())
    }
    /// " only small words " with a space around each, so whole words can be compared.
    fn plain(s: &str) -> String {
        let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        format!(" {} ", s.split_whitespace().collect::<Vec<_>>().join(" "))
    }
    /// The longest name found wins: "Minecraft Launcher" over "Minecraft". `=` in the list means the whole name.
    fn tab(&self, i: &Item) -> Option<&str> {
        if !["lnk", "url", "exe", "appref-ms"].contains(&i.ext.as_str()) {
            return None;
        }
        let name = Self::plain(&i.name);
        self.0.iter().filter(|(n, whole, _)| if *whole { *n == name } else { name.contains(n) }).max_by_key(|(n, ..)| n.len()).map(|(.., t)| t.as_str())
    }
}

/// Any listed word that matches sends the item to `tab`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Rule {
    pub tab: String,
    #[serde(default)]
    pub name: Vec<String>,
    #[serde(default)]
    pub ext: Vec<String>,
    #[serde(default)]
    pub target: Vec<String>,
}
impl Rule {
    /// One editable line: `steam, .pdf, in:autodesk`.
    pub fn words(&self) -> String {
        let e = self.ext.iter().map(|w| format!(".{w}"));
        let t = self.target.iter().map(|w| format!("in:{w}"));
        self.name.iter().cloned().chain(e).chain(t).collect::<Vec<_>>().join(", ")
    }
    pub fn set_words(&mut self, line: &str) {
        (self.name, self.ext, self.target) = Default::default();
        for w in line.to_lowercase().split(',').map(str::trim) {
            if let Some(t) = w.strip_prefix("in:").map(str::trim).filter(|t| !t.is_empty()) {
                self.target.push(t.into());
            } else if let Some(e) = w.strip_prefix('.').filter(|e| !e.is_empty()) {
                self.ext.push(e.into());
            } else if !w.is_empty() && w != "in:" && w != "." {
                self.name.push(w.into());
            }
        }
    }
    fn matches(&self, i: &Item) -> bool {
        let n = i.name.to_lowercase();
        self.name.iter().any(|w| n.contains(w.as_str()))
            || self.ext.contains(&i.ext)
            || self.target.iter().any(|w| i.target.contains(w.as_str()))
    }
}

// `default` lets files from older versions load: missing settings get their defaults.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct State {
    pub style: IconStyle,
    pub accent: Accent,
    pub wallpaper: Wallpaper,
    pub scene: Scene,
    /// Hide the normal Windows icons while DUCKDOCK runs.
    pub replace_icons: bool,
    pub icon_size: u32,
    /// Percent, on top of the scaling set in Windows.
    pub ui_size: u32,
    /// Percent.
    pub opacity: u32,
    pub snap: bool,
    /// While resizing, match the size of other fences.
    pub snap_size: bool,
    pub grid: bool,
    pub grid_size: u32,
    pub hide_on_double: bool,
    /// Dragging on the empty desktop makes a fence. When off, it only draws the rectangle.
    pub draw_fences: bool,
    pub peek: bool,
    pub one_click: bool,
    pub auto_update: bool,
    /// A version the user chose not to install.
    pub skip_version: String,
    /// The version that ran last time, to show what changed after an update.
    pub seen_version: String,
    /// What the downloaded update changes, shown once it runs.
    pub notes: Vec<String>,
    /// Plugins that are turned on.
    pub plugins: Vec<String>,
    pub fences: Vec<Fence>,
    pub groups: Vec<Group>,
    /// From before every group had its own. Only read, as the first value for groups without one.
    #[serde(skip_serializing)]
    pub faded: u32,
    pub rules: Vec<Rule>,
    /// Where items go when no rule matches.
    pub fallback: String,
}

impl Default for State {
    fn default() -> Self {
        let v = |s: &str| s.split('|').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
        let r = |tab: &str, name, ext, target| Rule { tab: tab.into(), name: v(name), ext: v(ext), target: v(target) };
        Self {
            style: IconStyle::Pixel,
            accent: Accent::Green,
            wallpaper: Wallpaper::Animated,
            scene: Scene::Duck,
            replace_icons: true,
            icon_size: 48,
            ui_size: 100,
            opacity: 92,
            snap: true,
            snap_size: true,
            grid: false,
            grid_size: 16,
            hide_on_double: true,
            draw_fences: true,
            peek: true,
            one_click: false,
            auto_update: true,
            skip_version: String::new(),
            seen_version: String::new(),
            notes: vec![],
            plugins: vec![],
            fences: vec![],
            groups: vec![Group { name: "Default".into(), faded: 35, ..Default::default() }],
            faded: 35,
            rules: vec![
                r("games", "league of legends|minecraft", "", "steam://rungameid|com.epicgames.launcher://|\\steamapps\\"),
                r("launchers", "steam|epic games|gog galaxy|battle.net|rockstar|curseforge|modrinth|faceit", "", ""),
                r("audio", "spotify|spicetify|reaper|ableton", "", "native instruments|image-line"),
                r("cad", "orcaslicer|scan2cad|qgis|prusaslicer", "dwg|step|stp|ipt|f3d", "autodesk"),
                r("fpv", "betaflight|inav|expresslrs|edgetx|cps dm", "", ""),
                r("work", "chatgpt|gemini|ollama|element|spark|obsidian|nextcloud|docker|claude", "", ""),
                r("video", "davinci|topaz|vlc|stremio", "mp4|mkv|mov", "blackmagic"),
                r("docs", "", "pdf|docx|doc|txt|md|xlsx|pptx|folder", ""),
                r("web", "google chrome|firefox|microsoft edge|opera|brave|vivaldi", "", ""),
                r("chat", "discord|whatsapp|messenger|telegram|signal|slack|teams|zoom", "", ""),
                r("dev", "visual studio|notepad++|github|putty|terminal", "", "\\jetbrains\\"),
                r("art", "photoshop|illustrator|lightroom|affinity|gimp|krita|inkscape|figma|blender", "", ""),
            ],
            fallback: "tools".into(),
        }
    }
}

impl State {
    pub fn load(path: &Path) -> Option<Self> {
        for p in [path.to_path_buf(), path.with_extension("bak")] {
            let Ok(text) = fs::read_to_string(&p) else { continue };
            match serde_json::from_str::<State>(&text) {
                Ok(mut s) => {
                    s.tidy();
                    return Some(s);
                }
                Err(_) => {
                    let _ = fs::copy(&p, p.with_extension("broken"));
                }
            }
        }
        None
    }
    /// Write to a temporary file first, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("tmp");
        let mut out = self.clone();
        out.fences.retain(|f| !f.note);
        for t in out.fences.iter_mut().flat_map(|f| &mut f.tabs).filter(|t| !t.plain()) {
            t.items.clear(); // comes from the folder, not from here
        }
        fs::write(&tmp, serde_json::to_string_pretty(&out)?)?;
        if path.exists() {
            let _ = fs::copy(path, path.with_extension("bak"));
        }
        fs::rename(&tmp, path)
    }
    /// Repair anything a hand edit could break.
    fn tidy(&mut self) {
        self.fences.retain(|f| !f.tabs.is_empty());
        self.icon_size = self.icon_size.clamp(16, 128);
        self.ui_size = self.ui_size.clamp(50, 200);
        self.opacity = self.opacity.clamp(40, 100);
        self.grid_size = self.grid_size.clamp(4, 256);
        if !self.groups.iter().any(|g| g.id == 0) {
            self.groups.insert(0, Group { name: "Default".into(), ..Default::default() });
        }
        for g in &mut self.groups {
            g.faded = if g.faded == 0 { self.faded } else { g.faded }.clamp(5, 95);
        }
        for f in &mut self.fences {
            if !self.groups.iter().any(|g| g.id == f.group) {
                f.group = 0;
            }
        }
        let mut seen = HashSet::new();
        for f in &mut self.fences {
            f.cur = f.cur.min(f.tabs.len() - 1);
            f.w = f.w.max(120);
            f.h = f.h.max(40);
            if !seen.insert(f.id) {
                f.id = seen.iter().max().unwrap() + 1;
                seen.insert(f.id);
            }
        }
    }
    pub fn next_id(&self) -> u32 {
        self.fences.iter().map(|f| f.id).max().unwrap_or(0) + 1
    }
    pub fn fence(&mut self, id: u32) -> Option<&mut Fence> {
        self.fences.iter_mut().find(|f| f.id == id)
    }
    pub fn target_tab(&self, i: &Item) -> &str {
        self.rules.iter().find(|r| r.matches(i)).map_or(&self.fallback, |r| &r.tab)
    }
    /// Make fences agree with what is on the desktop. Returns true if anything changed.
    pub fn reconcile(&mut self, items: &[Item]) -> bool {
        let real: HashSet<&str> = items.iter().map(|i| i.path.as_str()).collect();
        let mut seen = HashSet::new();
        let mut changed = false;
        for t in self.fences.iter_mut().flat_map(|f| &mut f.tabs).filter(|t| t.plain()) {
            let n = t.items.len();
            t.items.retain(|p| real.contains(p.as_str()) && seen.insert(p.clone()));
            changed |= n != t.items.len();
        }
        for i in items.iter().filter(|i| !seen.contains(&i.path)) {
            let want = self.target_tab(i).to_string();
            let fallback = self.fallback.clone();
            let find = |s: &Self, n: &str| {
                s.fences.iter().enumerate().find_map(|(a, f)| f.tabs.iter().position(|t| t.plain() && (n.is_empty() || t.name == n)).map(|b| (a, b)))
            };
            let (a, b) = find(self, &want).or_else(|| find(self, &fallback)).or_else(|| find(self, "")).unwrap_or_else(|| {
                let id = self.next_id();
                self.fences.push(Fence { id, x: 12, y: 12, w: 440, h: 300, tabs: vec![Tab::new(&fallback)], ..Default::default() });
                (self.fences.len() - 1, 0)
            });
            self.fences[a].tabs[b].items.push(i.path.clone());
            changed = true;
        }
        changed
    }
    /// Move an item to a place in a fence's open tab.
    pub fn move_item(&mut self, path: &str, to: u32, mut at: usize) {
        let Some(k) = self.fences.iter().position(|f| f.id == to && f.tab().plain()) else { return };
        if let Some(p) = self.fences[k].tab().items.iter().position(|i| i == path) {
            at -= (p < at) as usize;
        }
        for t in self.fences.iter_mut().flat_map(|f| &mut f.tabs).filter(|t| t.plain()) {
            t.items.retain(|i| i != path);
        }
        let items = &mut self.fences[k].tab_mut().items;
        items.insert(at.min(items.len()), path.into());
    }
    /// Give a new desktop item a place, unless it already has one.
    pub fn adopt(&mut self, path: &str, id: u32, tab: usize, at: usize) -> bool {
        if self.fences.iter().flat_map(|f| &f.tabs).any(|t| t.plain() && t.items.iter().any(|i| i == path)) {
            return false;
        }
        if let Some(t) = self.fence(id).and_then(|f| f.tabs.get_mut(tab)).filter(|t| t.plain()) {
            t.items.insert(at.min(t.items.len()), path.into());
            return true;
        }
        false
    }
    /// First start: sort everything and stack fences at both sides of the screen.
    pub fn first_layout(&mut self, items: &[Item], (ox, oy, sw, sh): (i32, i32, i32, i32), scale: f32) {
        let px = |v: i32| (v as f32 * scale) as i32;
        let gap = px(12);
        let groups: [(&[&[&str]], bool); 2] = [
            (&[&["games", "launchers"], &["audio"], &["fpv"], &["video"]], false),
            (&[&["work", "dev"], &["web", "chat"], &["cad", "art", "tools"], &["docs"]], true),
        ];
        let known = Known::load();
        let tab_of: Vec<String> = items.iter().map(|i| known.tab(i).unwrap_or(self.target_tab(i)).to_string()).collect();
        self.fences.clear();
        for (column, right) in groups {
            let w = if right { (sw * 29 / 100).min(px(700)) } else { (sw * 37 / 100).min(px(900)) };
            let first = self.fences.len();
            for names in column {
                let tabs: Vec<Tab> = names
                    .iter()
                    .map(|n| Tab {
                        name: n.to_string(),
                        list: *n == "docs",
                        items: items.iter().zip(&tab_of).filter(|(_, t)| t == n).map(|(i, _)| i.path.clone()).collect(),
                        ..Default::default()
                    })
                    .filter(|t| !t.items.is_empty())
                    .collect();
                if tabs.is_empty() {
                    continue;
                }
                let cols = ((w - px(12)) / px(86)).max(1);
                let rows = |t: &Tab| if t.list { (t.items.len() as i32 + 1) * px(20) } else { (t.items.len() as i32 + cols - 1) / cols * px(84) };
                let h = px(46) + tabs.iter().map(rows).max().unwrap();
                let id = self.next_id();
                let x = if right { ox + sw - gap - w } else { ox + gap };
                self.fences.push(Fence { id, x, w, h, tabs, ..Default::default() });
            }
            let col = &mut self.fences[first..];
            let total: i32 = col.iter().map(|f| f.h).sum();
            let room = sh - gap * (col.len() as i32 + 1);
            let mut y = oy + gap;
            for f in col {
                if total > room {
                    f.h = f.h * room / total;
                }
                f.y = y;
                y += f.h + gap;
            }
        }
        self.reconcile(items);
    }
}

impl State {
    pub fn group(&self, id: u32) -> &Group {
        self.groups.iter().find(|g| g.id == id).unwrap_or(&self.groups[0])
    }
    pub fn theme_of(&self, f: &Fence) -> Theme {
        self.group(f.group).color.map_or_else(|| self.accent.theme(), Theme::from)
    }
    /// A new group starts out like the default one.
    pub fn add_group(&mut self) -> u32 {
        let id = self.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        let used: Vec<_> = self.groups.iter().filter_map(|g| g.color).collect();
        let color = SWATCHES.into_iter().skip(1).find(|c| !used.contains(c));
        self.groups.push(Group { id, name: format!("group {id}"), color, idle: self.group(0).idle, faded: self.group(0).faded });
        id
    }
    /// Its fences return to the default group.
    pub fn remove_group(&mut self, id: u32) {
        if id != 0 {
            self.groups.retain(|g| g.id != id);
            self.fences.iter_mut().filter(|f| f.group == id).for_each(|f| f.group = 0);
        }
    }
    pub fn portals(&self) -> impl Iterator<Item = (&Tab, &str)> {
        self.fences.iter().flat_map(|f| &f.tabs).filter_map(|t| Some((t, t.folder.as_deref()?)))
    }
    /// Folders that portals are showing now.
    pub fn open_dirs(&self) -> HashSet<String> {
        self.fences.iter().flat_map(|f| &f.tabs).filter_map(|t| t.dir().map(String::from)).collect()
    }
    pub fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.fences.iter_mut().flat_map(|f| &mut f.tabs)
    }
    /// Remove matching tabs, and fences that end up empty.
    pub fn drop_tabs(&mut self, gone: impl Fn(&Tab) -> bool) {
        for f in &mut self.fences {
            let open = f.tabs.iter().take(f.cur + 1).filter(|t| !gone(t)).count();
            f.tabs.retain(|t| !gone(t));
            f.cur = open.saturating_sub(1);
        }
        self.fences.retain(|f| !f.tabs.is_empty());
    }
    /// Put a tab into a new fence, where nothing else is if possible. Returns the fence.
    pub fn place(&mut self, tab: Tab, (ox, oy, sw, sh): (i32, i32, i32, i32), (w, h): (i32, i32)) -> u32 {
        let free = |x: i32, y: i32| self.fences.iter().all(|f| x >= f.x + f.w + 8 || f.x >= x + w + 8 || y >= f.y + f.h + 8 || f.y >= y + h + 8);
        let step = 24;
        let spots = (0..(sh - h).max(1) / step + 1).flat_map(|r| (0..(sw - w).max(1) / step + 1).map(move |c| (ox + 12 + c * step, oy + 12 + r * step)));
        let (x, y) = spots
            .filter(|(x, y)| x + w <= ox + sw && y + h <= oy + sh)
            .find(|(x, y)| free(*x, *y))
            .unwrap_or((ox + (sw - w) / 2, oy + (sh - h) / 2));
        let id = self.next_id();
        self.fences.push(Fence { id, x, y, w, h, tabs: vec![tab], ..Default::default() });
        id
    }
}

/// The row that leads one folder up.
pub const UP: &str = "\\..";

/// `N:\a\b\music` becomes `N:\…\music`.
pub fn short_path(p: &str) -> String {
    let parts: Vec<&str> = p.split('\\').filter(|s| !s.is_empty()).collect();
    match parts.len() {
        0 => p.into(),
        1 => format!("{}\\", parts[0]),
        2 => format!("{}\\{}", parts[0], parts[1]),
        n => format!("{}\\…\\{}", parts[0], parts[n - 1]),
    }
}

/// Why a side stops where it does while resizing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why {
    /// In line with, or just before, this edge of that fence.
    Edge(i32, usize),
    /// As long as that fence.
    Size(usize),
    Screen,
}
/// Where the right or bottom side should stop while resizing. The same edges count as when
/// moving, plus the sizes of other fences. `sizes` are the fences as they are when unrolled.
#[derive(Clone, Copy)]
pub struct Stops<'a> {
    pub others: &'a [Box4],
    pub sizes: &'a [Box4],
    pub screen: Box4,
    pub gap: i32,
    pub edges: bool,
    pub same: bool,
}
impl Stops<'_> {
    /// Resize `r` by dragging the sides in `side` (-1 left or top, 1 right or bottom, 0 not at all).
    /// The opposite sides never move. Also returns why each direction stopped, if it snapped.
    pub fn resize(&self, r: Box4, side: (i8, i8), by: (i32, i32), min: (i32, i32), grid: Option<i32>) -> (Box4, [Option<(i32, Why)>; 2]) {
        let axis = |down: bool, dir: i8, pos: i32, len: i32, by: i32, min: i32, from: i32, room: i32| {
            if dir == 0 {
                return (pos, len, None);
            }
            let end = pos + len;
            let want = if dir > 0 { len + by } else { len - by };
            let now = if dir > 0 { pos } else { end - want };
            let probe = if down { (r.0, now, r.2, want) } else { (now, r.1, want, r.3) };
            let stop = if dir > 0 { self.find(probe, min, down) } else { self.mirrored(probe, min, down) };
            let mut new = stop.map_or(want, |s| s.0);
            if let (None, Some(step)) = (stop, grid) {
                // Where nothing is close, the side lands on a grid line.
                new = if dir > 0 { to_grid(pos + want, from, step) - pos } else { end - to_grid(end - want, from, step) };
                if new < min {
                    new += (min - new + step - 1) / step * step;
                }
            }
            if stop.is_none() {
                new = new.max(min); // a matching size may be smaller
            }
            let limit = if dir > 0 { from + room - pos } else { end - from };
            new = new.min(limit.max(min));
            (if dir > 0 { pos } else { end - new }, new, stop)
        };
        let s = self.screen;
        let (x, w, a) = axis(false, side.0, r.0, r.2, by.0, min.0, s.0, s.2);
        let (y, h, b) = axis(true, side.1, r.1, r.3, by.1, min.1, s.1, s.3);
        ((x, y, w, h), [a, b])
    }
    /// The same as `find` for the left or top side, by looking at everything in a mirror.
    fn mirrored(&self, r: Box4, min: i32, down: bool) -> Option<(i32, Why)> {
        let flip = |r: &Box4| if down { (r.0, -(r.1 + r.3), r.2, r.3) } else { (-(r.0 + r.2), r.1, r.2, r.3) };
        let others: Vec<_> = self.others.iter().map(flip).collect();
        let m = Stops { others: &others, screen: flip(&self.screen), ..*self };
        m.find(flip(&r), min, down).map(|(len, why)| (len, if let Why::Edge(at, i) = why { Why::Edge(-at, i) } else { why }))
    }
    /// `down` is false for the width and true for the height. Returns the new length.
    pub fn find(&self, (x, y, w, h): Box4, min: i32, down: bool) -> Option<(i32, Why)> {
        let turn = |r: &Box4| if down { (r.1, r.3, r.0, r.2) } else { (r.0, r.2, r.1, r.3) };
        let (from, want, side, across) = turn(&(x, y, w, h));
        let mut c = vec![];
        if self.edges {
            for (i, o) in self.others.iter().enumerate() {
                let (a, len, start, wide) = turn(o);
                let away = (start - (side + across)).max(side - (start + wide)).max(0);
                c.push((a + len - from, Why::Edge(a + len, i), away));
                c.push((a - self.gap - from, Why::Edge(a, i), away));
            }
            let (a, len, ..) = turn(&self.screen);
            c.push((a + len - self.gap - from, Why::Screen, 0));
            c.retain(|(len, ..)| *len >= min);
        }
        if self.same {
            c.extend(self.sizes.iter().enumerate().map(|(i, o)| (turn(o).1, Why::Size(i), 0)));
        }
        let rank = |w: &Why| match w {
            Why::Edge(..) => 0,
            Why::Size(_) => 1,
            Why::Screen => 2,
        };
        c.into_iter().filter(|(l, ..)| (l - want).abs() < self.gap * 3 / 4).min_by_key(|(l, why, away)| ((l - want).abs(), rank(why), *away)).map(|(l, why, _)| (l, why))
    }
}

/// Nearest grid line, counted from `origin`.
pub fn to_grid(v: i32, origin: i32, step: i32) -> i32 {
    origin + ((v - origin) as f32 / step as f32).round() as i32 * step
}

/// Where one side of a moving fence would snap to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Near {
    pub pos: i32,
    /// The edge it lines up with, and which fence that belongs to. None for a screen edge.
    pub line: Option<(i32, usize)>,
}
type Box4 = (i32, i32, i32, i32);

/// Where a note goes: the free place closest to the top right that covers no fence.
/// Returns how much of the fences it covers as well, which is 0 unless the screen is full.
pub fn free_spot(taken: &[Box4], (ox, oy, sw, sh): Box4, (w, h): (i32, i32), gap: i32) -> (i32, i32, i64) {
    // Any free place can be slid up and to the right until it touches something, so only those are tried.
    let (right, bottom) = (ox + sw - gap - w, oy + sh - gap - h);
    let mut xs: Vec<i32> = taken.iter().map(|t| t.0 - gap - w).chain([right]).filter(|x| *x >= ox + gap && *x <= right).collect();
    let mut ys: Vec<i32> = taken.iter().map(|t| t.1 + t.3 + gap).chain([oy + gap]).filter(|y| *y >= oy && *y <= bottom).collect();
    xs.sort_by_key(|x| -x);
    ys.sort();
    let covers = |x: i32, y: i32| -> i64 {
        let side = |a: i32, al: i32, b: i32, bl: i32| ((a + al).min(b + bl + gap) - a.max(b - gap)).max(0) as i64;
        taken.iter().map(|t| side(x, w, t.0, t.2) * side(y, h, t.1, t.3)).sum()
    };
    let all = xs.iter().flat_map(|x| ys.iter().map(move |y| (*x, *y)));
    let mut best = (right, oy + gap, covers(right, oy + gap));
    for (x, y) in all {
        let c = covers(x, y);
        if c < best.2 {
            best = (x, y, c);
        }
        if best.2 == 0 {
            break;
        }
    }
    best
}

/// Snap a moving fence to the screen edges and to other fences, separately for x and y.
pub fn snap((x, y, w, h): Box4, others: &[Box4], screens: &[Box4], gap: i32) -> (Option<Near>, Option<Near>) {
    let side = |v: i32, size: i32, from: i32, to: i32, flip: bool| {
        let turn = |r: &Box4| if flip { (r.1, r.3, r.0, r.2) } else { (r.0, r.2, r.1, r.3) };
        let mut c = vec![];
        for s in screens {
            let (a, len, ..) = turn(s);
            c.extend([a + gap, a + len - gap - size].map(|pos| (Near { pos, line: None }, 0)));
        }
        for (i, o) in others.iter().enumerate() {
            let (a, len, start, across) = turn(o);
            let away = (start - to).max(from - (start + across)).max(0);
            let end = a + len;
            for (pos, line) in [(a, a), (end - size, end), (end + gap, end), (a - gap - size, a)] {
                c.push((Near { pos, line: Some((line, i)) }, away));
            }
        }
        // The smallest move wins, then a fence over a screen edge, then the closest fence.
        c.into_iter().filter(|(n, _)| (n.pos - v).abs() < gap * 3 / 4).min_by_key(|(n, d)| ((n.pos - v).abs(), n.line.is_none(), *d)).map(|(n, _)| n)
    };
    (side(x, w, y, y + h, false), side(y, h, x, x + w, true))
}
/// The line drawn while snapped: along the shared edge, across both fences.
pub fn guides((x, y): (Option<Near>, Option<Near>), r: Box4, others: &[Box4], t: i32) -> Vec<Box4> {
    let span = |a: i32, al: i32, b: i32, bl: i32| (a.min(b), (a + al).max(b + bl) - a.min(b));
    let mut out = vec![];
    if let Some((at, i)) = x.and_then(|n| n.line) {
        let (from, len) = span(r.1, r.3, others[i].1, others[i].3);
        out.push((at - t / 2, from, t, len));
    }
    if let Some((at, i)) = y.and_then(|n| n.line) {
        let (from, len) = span(r.0, r.2, others[i].0, others[i].2);
        out.push((from, at - t / 2, len, t));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_files_from_version_0_1() {
        let old = r#"{"style":"phosphor","accent":"ice","wallpaper":"still","replace_icons":true,"rules":[],"fallback":"tools",
            "fences":[{"id":3,"x":1,"y":2,"w":300,"h":200,"rolled":false,"cur":0,"tabs":[{"name":"a","list":false,"items":["x"]}]}]}"#;
        let s: State = serde_json::from_str(old).unwrap();
        assert_eq!((s.style, s.icon_size, s.snap, s.grid), (IconStyle::Phosphor, 48, true, false));
        assert_eq!(s.fences[0].tabs[0].items, ["x"]);
    }
    #[test]
    fn portals_never_take_or_lose_desktop_icons() {
        let it = items();
        let portal = Tab { folder: Some("N:\\x".into()), items: vec!["N:\\x\\song.mp3".into()], ..Tab::new("tools") };
        let mut s = State { fences: vec![Fence { id: 1, tabs: vec![portal], ..Default::default() }], ..State::default() };
        assert!(s.reconcile(&it));
        assert_eq!(s.fences[0].tabs[0].items.len(), 1);
        assert_eq!(s.fences[1].tabs[0].items.len(), 5);
        s.move_item(&it[0].path, 1, 0); // dropping on a portal does nothing
        assert_eq!((s.fences[0].tabs[0].items.len(), s.fences[1].tabs[0].items.len()), (1, 5));
        s.drop_tabs(|t| t.folder.is_some());
        assert_eq!(s.fences.len(), 1);
        assert!(!s.reconcile(&it));
    }
    #[test]
    fn groups_come_and_go_without_losing_fences() {
        let mut s = State { fences: (1..4).map(|id| Fence { id, tabs: vec![Tab::new("x")], ..Default::default() }).collect(), ..State::default() };
        let (a, b) = (s.add_group(), s.add_group());
        assert!(a != b && s.group(a).color.is_some() && s.group(a).color != s.group(b).color);
        s.fences[0].group = a;
        assert_eq!(s.theme_of(&s.fences[0]).green, s.group(a).color.unwrap());
        assert_eq!(s.theme_of(&s.fences[1]).green, s.accent.theme().green);
        s.remove_group(a);
        s.remove_group(0); // always stays
        assert!(s.fences.iter().all(|f| f.group == 0) && s.groups.len() == 2);
        s.fences[1].group = 99;
        s.groups.clear();
        s.tidy();
        assert_eq!((s.fences[1].group, s.groups.len()), (0, 1));
    }
    #[test]
    fn every_group_has_its_own_fade_level() {
        // a file from when there was one level for all
        let old = r#"{"faded":60,"groups":[{"id":0,"name":"Default","idle":"fade"},{"id":1,"name":"b","idle":"fade"}]}"#;
        let mut s: State = serde_json::from_str(old).unwrap();
        s.tidy();
        assert_eq!((s.group(0).faded, s.group(1).faded), (60, 60));
        s.groups[1].faded = 20;
        let mut s: State = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        s.tidy();
        assert_eq!((s.group(0).faded, s.group(1).faded), (60, 20));
    }
    #[test]
    fn colours_are_read_and_written() {
        assert_eq!(from_hex(" #9DFCaf"), Some([157, 252, 175]));
        assert!(["", "#fff", "#12345g", "1234567", "#+12345"].into_iter().all(|s| from_hex(s).is_none()));
        for c in SWATCHES {
            assert_eq!(from_hex(&hex(c)), Some(c));
            assert_eq!(Theme::from(c).green, c);
        }
    }
    #[test]
    fn portals_open_folders_but_never_leave_their_own() {
        let mut t = Tab { folder: Some("N:\\Muzyka\\".into()), ..Tab::new("x") };
        assert!(t.up().is_none() && !t.enter("N:\\Muzyka2") && !t.enter("N:\\"));
        assert!(t.enter("N:\\Muzyka\\Beaty") && t.enter("n:\\muzyka\\Beaty\\2026"));
        assert_eq!(t.up().unwrap(), "n:\\muzyka\\Beaty\\2026");
        assert_eq!(t.dir(), Some("n:\\muzyka\\Beaty"));
        assert!(t.up().is_some() && t.at.is_none() && t.up().is_none());
        assert_eq!(t.dir(), Some("N:\\Muzyka\\"));
        let mut c = Tab { folder: Some("C:\\".into()), ..Tab::new("c") };
        assert!(c.enter("C:\\Windows") && c.up().is_some() && c.dir() == Some("C:\\"));
        // where you are is forgotten on restart
        c.enter("C:\\Windows");
        assert!(!serde_json::to_string(&c).unwrap().contains("Windows"));
    }
    #[test]
    fn rule_words_survive_a_round_trip() {
        for r in State::default().rules {
            let mut n = Rule { tab: r.tab.clone(), ..Default::default() };
            n.set_words(&r.words());
            assert_eq!((n.name, n.ext, n.target), (r.name, r.ext, r.target));
        }
        let mut r = Rule::default();
        r.set_words(" ,Żółw, .PDF,in: Steam ,in:,.");
        assert_eq!(r.words(), "żółw, .pdf, in:steam");
    }
    #[test]
    fn grid_and_free_places() {
        assert_eq!([7, 8, 24, -9].map(|v| to_grid(v, 0, 16)), [0, 16, 32, -16]);
        assert_eq!(to_grid(250, 235, 32), 235);
        let mut s = State::default();
        for _ in 0..4 {
            s.place(Tab::new("x"), (0, 0, 1000, 700), (300, 200));
        }
        for a in 0..4 {
            for b in 0..a {
                let (a, b) = (&s.fences[a], &s.fences[b]);
                assert!(a.x >= b.x + b.w || b.x >= a.x + a.w || a.y >= b.y + b.h || b.y >= a.y + a.h);
            }
        }
        assert_eq!(short_path("D:\\Music\\Albums\\BEATS"), "D:\\…\\BEATS");
        assert_eq!(short_path("C:\\"), "C:\\");
    }
    fn item(name: &str, ext: &str, target: &str) -> Item {
        Item { path: format!("C:\\{name}.{ext}"), name: name.into(), ext: ext.into(), target: target.into(), ..Default::default() }
    }
    fn items() -> Vec<Item> {
        vec![
            item("Factorio", "url", "steam://rungameid/427520"),
            item("Steam", "lnk", "c:\\program files (x86)\\steam\\steam.exe"),
            item("FL Studio 2024", "lnk", "c:\\program files\\image-line\\fl64.exe"),
            item("CV", "pdf", ""),
            item("Recuva", "lnk", "recuva64.exe"),
        ]
    }
    fn all(s: &State) -> Vec<String> {
        let mut v: Vec<_> = s.fences.iter().flat_map(|f| &f.tabs).flat_map(|t| t.items.clone()).collect();
        v.sort();
        v
    }
    #[test]
    fn rules_sort_items() {
        let s = State::default();
        let t: Vec<_> = items().iter().map(|i| s.target_tab(i).to_string()).collect();
        assert_eq!(t, ["games", "launchers", "audio", "docs", "tools"]);
    }
    #[test]
    fn popular_programs_are_known_on_the_first_start() {
        let k = Known::load();
        let tab = |n: &str| k.tab(&item(n, "lnk", "")).map(String::from);
        for (n, t) in [
            ("Google Chrome", "web"),
            ("Visual Studio Code", "dev"),
            ("Notepad++", "dev"),
            ("Counter-Strike 2", "games"),
            ("Tom Clancy's Rainbow Six® Siege", "games"),
            ("Minecraft Launcher", "launchers"),
            ("Minecraft", "games"),
            ("Rust", "games"),
            ("Adobe Photoshop 2026", "art"),
            ("7-Zip File Manager", "tools"),
            ("Baldur's Gate 3", "games"),
            ("Discord", "chat"),
        ] {
            assert_eq!(tab(n).as_deref(), Some(t), "{n}");
        }
        // Parts of words and documents do not count.
        assert!(tab("Rust Book").is_none() && tab("Steamboat").is_none() && k.tab(&item("Discord notes", "pdf", "")).is_none());
        let mut names: Vec<_> = k.0.iter().map(|e| &e.0).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "a name is listed twice");
        // Every tab of the list has a place on the desktop.
        let tabs: HashSet<_> = k.0.iter().map(|e| e.2.clone()).collect();
        let it: Vec<_> = tabs.iter().map(|t| item(k.0.iter().find(|e| e.2 == *t).unwrap().0.trim(), "lnk", "")).collect();
        let mut s = State::default();
        s.first_layout(&it, (0, 0, 3440, 1400), 1.);
        for t in tabs {
            assert_eq!(s.fences.iter().flat_map(|f| &f.tabs).find(|x| x.name == t).map(|x| x.items.len()), Some(1), "{t}");
        }
    }
    #[test]
    fn first_layout_places_every_item_once_and_on_screen() {
        let (mut s, it) = (State::default(), items());
        s.first_layout(&it, (0, 0, 1600, 300), 1.);
        let mut want: Vec<_> = it.iter().map(|i| i.path.clone()).collect();
        want.sort();
        assert_eq!(all(&s), want);
        assert!(s.fences.iter().all(|f| f.y + f.h <= 300 && f.x + f.w <= 1600));
        assert!(!s.reconcile(&it));
        // A 1920x1200 laptop at each scaling Windows offers for it.
        for scale in [1., 1.25, 1.5, 1.75] {
            let (w, h) = (1920, 1200 - (48. * scale) as i32);
            s.first_layout(&it, (0, 0, w, h), scale);
            assert!(s.fences.iter().all(|f| f.x >= 0 && f.y >= 0 && f.y + f.h <= h && f.x + f.w <= w));
            let apart = |a: &Fence, b: &Fence| a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
            assert!(s.fences.iter().all(|a| s.fences.iter().all(|b| a.id == b.id || apart(a, b))), "{scale}");
        }
    }
    #[test]
    fn reconcile_survives_missing_tabs_and_deleted_files() {
        let mut it = items();
        let mut s = State::default();
        assert!(s.reconcile(&it)); // no fences at all: one is created
        assert_eq!(all(&s).len(), 5);
        it.remove(0);
        assert!(s.reconcile(&it));
        assert_eq!(all(&s).len(), 4);
    }
    #[test]
    fn move_item_reorders_and_never_duplicates() {
        let mut s = State::default();
        s.fences = vec![
            Fence { id: 1, tabs: vec![Tab { items: vec!["a".into(), "b".into(), "c".into()], ..Tab::new("x") }], ..Default::default() },
            Fence { id: 2, tabs: vec![Tab::new("y")], ..Default::default() },
        ];
        s.move_item("a", 1, 2);
        assert_eq!(s.fences[0].tabs[0].items, ["b", "a", "c"]);
        s.move_item("a", 2, 99);
        assert_eq!((s.fences[0].tabs[0].items.len(), s.fences[1].tabs[0].items.len()), (2, 1));
        s.move_item("b", 99, 0);
        assert_eq!(all(&s), ["a", "b", "c"]);
    }
    #[test]
    fn save_load_and_recover_from_damage() {
        let p = std::env::temp_dir().join(format!("duckdock-test-{}", std::process::id())).join("state.json");
        let mut s = State::default();
        s.first_layout(&items(), (0, 0, 1600, 900), 1.);
        s.save(&p).unwrap();
        s.save(&p).unwrap();
        fs::write(&p, "{ broken").unwrap();
        assert_eq!(State::load(&p).unwrap().fences, s.fences);
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
    #[test]
    fn notes_look_for_a_free_place() {
        let (s, size) = ((0, 0, 1000, 800), (300, 150));
        assert_eq!(free_spot(&[], s, size, 10), (690, 10, 0));
        // under what stands in the corner, and next to a full column
        assert_eq!(free_spot(&[(650, 10, 340, 200)], s, size, 10), (690, 220, 0));
        assert_eq!(free_spot(&[(650, 10, 340, 700)], s, size, 10), (340, 10, 0));
        // a gap that fits exactly between two fences
        assert_eq!(free_spot(&[(0, 0, 1000, 300), (0, 470, 1000, 330)], s, size, 10), (690, 310, 0));
        // no room at all: still on the screen, over as little as possible
        let (x, y, c) = free_spot(&[(0, 0, 1000, 700)], s, size, 10);
        assert!(c > 0 && x == 690 && y >= 0 && y + 150 <= 800);
    }
    #[test]
    fn snaps_to_edges_and_neighbours() {
        let scr = [(0, 0, 1000, 800)];
        let at = |n: (Option<Near>, Option<Near>)| (n.0.map(|n| n.pos), n.1.map(|n| n.pos));
        assert_eq!(at(snap((8, 300, 100, 100), &[], &scr, 12)), (Some(12), None));
        let others = [(100, 600, 100, 100), (100, 50, 100, 100)];
        let r = (215, 45, 100, 120);
        let n = snap(r, &others, &scr, 12);
        assert_eq!(at(n), (Some(212), Some(50)));
        // Both others share that edge; the line goes to the one next to it.
        assert_eq!(n.0.unwrap().line, Some((200, 1)));
        assert_eq!(guides(n, (212, 50, 100, 120), &others, 2), [(199, 50, 2, 120), (100, 49, 212, 2)]);
        assert!(guides(snap((8, 300, 100, 100), &[], &scr, 12), (12, 300, 100, 100), &[], 2).is_empty());
    }
    #[test]
    fn resizing_stops_at_edges_sizes_and_the_screen() {
        // disks, telemetry, clock and weather as they stood on a real desktop
        let disks = (1596, 12, 400, 250);
        let others = [(2004, 12, 352, 288), (980, 32, 319, 143), (2455, 12, 352, 288)];
        let at = |r: Box4, edges, same| {
            let s = Stops { others: &others, sizes: &others, screen: (0, 0, 3440, 1404), gap: 12, edges, same };
            (s.find(r, 150, false), s.find(r, 124, true))
        };
        let d = |w, h| (disks.0, disks.1, w, h);
        // just before telemetry, and level with its bottom
        assert_eq!(at(d(391, 283), true, true), (Some((396, Why::Edge(2004, 0))), Some((288, Why::Edge(300, 0)))));
        // only sizes
        assert_eq!(at(d(391, 283), false, true), (None, Some((288, Why::Size(0)))));
        assert_eq!(at(d(326, 150), true, true).0, Some((319, Why::Size(1))));
        // nothing near, or everything turned off
        assert_eq!(at(d(600, 500), true, true), (None, None));
        assert_eq!(at(d(391, 283), false, false), (None, None));
        // the screen edge, and never smaller than the minimum because of an edge
        assert_eq!(at((3000, 1000, 425, 390), true, true), (Some((428, Why::Screen)), Some((392, Why::Screen))));
        assert_eq!(at((1900, 12, 95, 200), true, false).0, None);
    }
    #[test]
    fn every_side_resizes_and_the_opposite_one_stays() {
        let others = [(100, 100, 200, 200), (700, 500, 200, 100)];
        let s = Stops { others: &others, sizes: &others, screen: (0, 0, 1000, 800), gap: 12, edges: true, same: false };
        let (r, min) = ((400, 320, 250, 160), (150, 124));
        // left side: stops 12 after the neighbour on the left
        let (n, why) = s.resize(r, (-1, 0), (-85, 50), min, None);
        assert_eq!((n, why[0].map(|w| w.1)), ((312, 320, 338, 160), Some(Why::Edge(300, 0))));
        // top side: level with a neighbour's top
        let (n, why) = s.resize(r, (0, -1), (50, -215), min, None);
        assert_eq!((n, why[1].map(|w| w.1)), ((400, 100, 250, 380), Some(Why::Edge(100, 0))));
        for x in -1..=1 {
            for y in -1..=1 {
                for d in [-900, -300, -37, 0, 41, 300, 900] {
                    for grid in [None, Some(32)] {
                        let (n, _) = s.resize(r, (x, y), (d, d), min, grid);
                        assert!(n.2 >= min.0 && n.3 >= min.1 && n.0 >= 0 && n.1 >= 0 && n.0 + n.2 <= 1000 && n.1 + n.3 <= 800, "{n:?}");
                        assert!(x < 0 || n.0 == r.0);
                        assert!(x > 0 || n.0 + n.2 == r.0 + r.2);
                        assert!(y < 0 || n.1 == r.1);
                        assert!(y > 0 || n.1 + n.3 == r.1 + r.3);
                    }
                }
            }
        }
        let free = Stops { edges: false, ..s };
        assert_eq!(free.resize(r, (-1, -1), (-70, -70), min, Some(32)).0, (320, 256, 330, 224));
    }
    #[test]
    fn dropped_files_land_where_they_were_dropped() {
        let tab = Tab { items: vec!["a".into(), "b".into()], ..Tab::new("x") };
        let mut s = State { fences: vec![Fence { id: 7, tabs: vec![tab], ..Default::default() }], ..State::default() };
        s.adopt("new", 7, 0, 1);
        s.adopt("new", 7, 0, 0); // already placed
        s.adopt("other", 7, 5, 0); // that tab is gone
        assert_eq!(s.fences[0].tabs[0].items, ["a", "new", "b"]);
    }
}

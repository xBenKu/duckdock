//! How one fence looks, and what is under the mouse. No Windows code here.
use crate::canvas::{Canvas, Fonts, Img, Rect};
use crate::model::{Fence, Theme};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Tab(usize),
    Roll,
    Menu,
    Head,
    Item(usize),
    /// An edge or corner: -1 left or top, 1 right or bottom.
    Side(i8, i8),
    Body,
}
#[derive(Default, Clone)]
pub struct Look {
    pub hover: bool,
    pub peek: bool,
    pub over: bool,
    pub hot: Option<usize>,
    pub sel: Option<String>,
    pub scroll: i32,
    pub rename: Option<String>,
    /// What is written in the plugin's text box.
    pub input: String,
    pub typing: bool,
    /// The file row that Enter opens, counted among file rows.
    pub pick: usize,
}
#[derive(Default)]
pub struct Label<'a> {
    pub name: &'a str,
    pub ext: &'a str,
    pub size: Option<u64>,
    pub when: &'a str,
    pub img: Option<&'a Img>,
    pub original: Option<&'a Img>,
}

/// Screen scaling, icon size before scaling, and background opacity (0 to 255).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Metrics {
    pub s: f32,
    pub icon: f32,
    pub alpha: u32,
}
impl Metrics {
    /// Room for an icon and two lines of its name. Small icons still need space for the text.
    pub fn cell(self) -> (i32, i32) {
        (px((self.icon + 38.).max(72.), self.s), px(self.icon + 36., self.s))
    }
}
/// Lines of a list sit close together, like in a terminal.
const LINE: f32 = 20.;
/// Bytes the way `dir` writes them: 1,234,567. Larger files are rounded so the column stays narrow.
pub fn bytes(n: u64) -> String {
    let (n, unit) = match n {
        0..10_000_000 => (n, ""),
        10_000_000..10_000_000_000 => (n >> 20, " MB"),
        _ => (n >> 30, " GB"),
    };
    let d = n.to_string();
    let parts: Vec<&str> = d.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).unwrap()).collect();
    parts.join(",") + unit
}

pub fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}
pub fn head_h(s: f32) -> i32 {
    px(35., s)
}

pub struct Layout {
    pub tabs: Vec<Rect>,
    pub roll: Rect,
    pub menu: Rect,
    pub body: Rect,
    pub cells: Vec<Rect>,
    pub content: i32,
}
/// How the rows marked `big` are drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Big {
    /// The pixel font at this size.
    Pixel(f32),
    /// Built from `#`: characters across and down for every block of a digit.
    Ascii(i32, i32),
    /// Filled blocks this many pixels wide.
    Block(i32),
}
/// Height of a filled block.
fn block_h(n: i32) -> i32 {
    n * 6 / 5
}
/// Characters that can be built from `#`, five blocks high.
const BLOCKS: [(char, [&str; 5]); 15] = [
    ('0', ["###", "#.#", "#.#", "#.#", "###"]),
    ('1', [".#.", "##.", ".#.", ".#.", "###"]),
    ('2', ["###", "..#", "###", "#..", "###"]),
    ('3', ["###", "..#", "###", "..#", "###"]),
    ('4', ["#.#", "#.#", "###", "..#", "..#"]),
    ('5', ["###", "#..", "###", "..#", "###"]),
    ('6', ["###", "#..", "###", "#.#", "###"]),
    ('7', ["###", "..#", "..#", "..#", "..#"]),
    ('8', ["###", "#.#", "###", "#.#", "###"]),
    ('9', ["###", "#.#", "###", "..#", "###"]),
    (':', [".", "#", ".", "#", "."]),
    // As wide as the colon, so a blinking clock stands still.
    (' ', [".", ".", ".", ".", "."]),
    ('A', [".#.", "#.#", "###", "#.#", "#.#"]),
    ('P', ["###", "#.#", "###", "#..", "#.."]),
    ('M', ["#...#", "##.##", "#.#.#", "#...#", "#...#"]),
];
/// Distance between lines of `#` at 100% scaling.
const ASCII_LINE: f32 = 12.;

fn blocks(text: &str) -> Option<Vec<[&'static str; 5]>> {
    text.chars().map(|c| BLOCKS.iter().find(|b| b.0 == c).map(|b| b.1)).collect()
}
/// As big as the fence allows. The pixel font grows in whole steps and gives way to ASCII
/// digits as soon as those have room for at least three characters per block.
fn big_size(f: &Fence, w: i32, h: i32, s: f32, fonts: &mut Fonts) -> Big {
    let rows = &f.tab().rows;
    let big: Vec<&str> = rows.iter().filter(|r| r.big).map(|r| r.text.as_str()).collect();
    if big.is_empty() {
        return Big::Pixel(32. * s);
    }
    let other: i32 = rows.iter().filter(|r| !r.big).map(|r| row_h(r, Big::Pixel(0.), s)).sum();
    let (room_w, room_h) = (w - px(22., s), (h - other - px(8., s)) / big.len() as i32);
    let cw = fonts.width("#", 180. * s) as f32 / 10.;
    let cols = big.iter().map(|t| blocks(t).map(|b| b.iter().map(|g| g[0].len() as i32 + 1).sum::<i32>() - 1)).collect::<Option<Vec<_>>>();
    if let Some(cols) = cols.and_then(|c| c.into_iter().max()) {
        if rows.iter().any(|r| r.big && ["solid", "dots"].contains(&r.digits.as_str())) {
            let n = (1..400).take_while(|n| cols * n <= room_w && big_h(Big::Block(*n), s) <= room_h).last();
            return n.filter(|n| *n >= 3).map_or(Big::Pixel(32. * s), Big::Block);
        }
        let shape = |n: i32| Big::Ascii(n, (n as f32 * 0.6).round() as i32);
        let fits = |n: i32| (cols * n) as f32 * cw <= room_w as f32 && big_h(shape(n), s) <= room_h;
        if let Some(n) = (3..60).take_while(|n| fits(*n)).last() {
            return shape(n);
        }
    }
    let mut n = 2;
    while n < 40 && big_h(Big::Pixel(16. * (n + 1) as f32 * s), s) <= room_h && big.iter().all(|t| fonts.width(t, 16. * (n + 1) as f32 * s) <= room_w) {
        n += 1;
    }
    Big::Pixel(16. * n as f32 * s)
}
fn big_h(b: Big, s: f32) -> i32 {
    match b {
        Big::Pixel(size) => (size * 1.03).round() as i32,
        Big::Block(n) => 5 * block_h(n) + px(10., s),
        Big::Ascii(_, m) => px(5. * m as f32 * ASCII_LINE + 10., s),
    }
}
fn row_h(r: &crate::plugins::Row, big: Big, s: f32) -> i32 {
    if r.big {
        big_h(big, s)
    } else {
        // Plugin lines without a bar sit close together, like in a terminal.
        px(if r.input.is_some() { 32. } else if r.tight { 17. } else if r.bar.is_some() { 28. } else { 22. }, s)
    }
}
pub fn title(f: &Fence, i: usize) -> String {
    let t = &f.tabs[i];
    // Portals show a real path, so they get no slash of their own.
    if let Some(root) = &t.folder {
        let inside = t.at.as_ref().and_then(|a| a.get(root.trim_end_matches('\\').len()..)).unwrap_or_default();
        t.name.clone() + inside
    } else { format!("/{}", t.name) }
}
/// Cells are already moved by the scroll position.
pub fn layout(f: &Fence, w: i32, h: i32, scroll: i32, m: Metrics, fonts: &mut Fonts) -> Layout {
    let s = m.s;
    let p = |v| px(v, s);
    let hh = head_h(s);
    let mut x = p(11.);
    let max = ((w - p(80.)) / f.tabs.len() as i32).max(p(24.));
    let tabs = (0..f.tabs.len())
        .map(|i| {
            let tw = fonts.width(&title(f, i), 19. * s).min(max);
            let r = Rect::new(x, 0, tw, hh);
            x += tw + p(16.);
            r
        })
        .collect();
    let b = p(24.);
    let menu = Rect::new(w - p(8.) - b, (hh - b) / 2, b, b);
    let roll = Rect::new(menu.x - p(4.) - b, menu.y, b, b);
    let body = Rect::new(p(1.), hh, w - p(2.), h - hh - p(1.));
    let plugin = f.tab().plugin.is_some();
    let n = if plugin { f.tab().rows.len() } else { f.tab().items.len() } as i32;
    let (mut cells, content);
    if f.tab().list || plugin {
        let rh = p(LINE);
        let mut y = body.y + p(4.) - scroll;
        let big = if plugin { big_size(f, body.w, body.h, s, fonts) } else { Big::Pixel(0.) };
        cells = (0..n as usize)
            .map(|i| {
                let r = Rect::new(body.x, y, body.w, if plugin { row_h(&f.tab().rows[i], big, s) } else { rh });
                y += r.h;
                r
            })
            .collect::<Vec<_>>();
        // A list ends with the totals.
        content = y + scroll - body.y + p(4.) + if plugin || n == 0 { 0 } else { rh };
    } else {
        let inner = body.w - p(10.);
        let (cw, ch) = m.cell();
        let cols = (inner / cw).max(1);
        let cw = inner / cols;
        content = (n + cols - 1) / cols * ch + p(8.);
        cells = (0..n)
            .map(|i| Rect::new(body.x + p(5.) + i % cols * cw, body.y + p(5.) + i / cols * ch - scroll, cw, ch))
            .collect();
    }
    if h <= hh {
        cells.clear();
    }
    Layout { tabs, roll, menu, body, cells, content }
}
impl Layout {
    pub fn max_scroll(&self) -> i32 {
        (self.content - self.body.h).max(0)
    }
    pub fn hit(&self, x: i32, y: i32, w: i32, h: i32, s: f32) -> Hit {
        let (e, c, g) = (px(5., s), px(14., s), px(16., s));
        let (mut l, mut r) = (x < e, x >= w - e);
        let (mut t, mut b) = (y < e, y >= h - e);
        if h <= head_h(s) {
            (t, b) = (false, false); // rolled up: only its width can change
        } else {
            let corner = x >= w - g && y >= h - g; // the visible grip
            if l || r || corner {
                (t, b) = (t || y < c, b || y >= h - c || corner);
            }
            if t || b {
                (l, r) = (l || x < c, r || x >= w - c);
            }
        }
        if l || r || t || b {
            return Hit::Side(r as i8 - l as i8, b as i8 - t as i8);
        }
        if y < head_h(s) {
            if self.roll.has(x, y) {
                return Hit::Roll;
            }
            if self.menu.has(x, y) {
                return Hit::Menu;
            }
            return self.tabs.iter().position(|r| r.has(x, y)).map_or(Hit::Head, Hit::Tab);
        }
        self.cells.iter().position(|r| r.has(x, y)).map_or(Hit::Body, Hit::Item)
    }
    /// Where a dropped item would be inserted.
    pub fn insert_at(&self, x: i32, y: i32, list: bool) -> usize {
        self.cells
            .iter()
            .position(|r| if list { y < r.y + r.h / 2 } else { y < r.y + r.h && x < r.x + r.w / 2 })
            .unwrap_or(self.cells.len())
    }
}

/// An icon with its name under it.
pub fn cell(c: &mut Canvas, fonts: &mut Fonts, r: Rect, it: &Label, hot: bool, m: Metrics, ink: crate::canvas::Rgb) {
    let p = |v| px(v, m.s);
    let n = p(m.icon);
    if let Some(i) = if hot { it.original.or(it.img) } else { it.img } {
        c.image(r.x + (r.w - n) / 2, r.y + p(5.), n, i);
    }
    let fs = 15. * m.s;
    for (k, line) in fonts.wrap2(it.name, fs, r.w - p(6.)).iter().enumerate() {
        let lw = fonts.width(line, fs);
        c.text(fonts, r.x + (r.w - lw) / 2, r.y + p(m.icon + 7.) + k as i32 * p(13.), line, fs, ink);
    }
}

pub fn paint<'a>(
    f: &Fence,
    (w, h): (i32, i32),
    look: &Look,
    m: Metrics,
    th: &Theme,
    fonts: &mut Fonts,
    item: impl Fn(&str) -> Option<Label<'a>>,
) -> Canvas {
    let s = m.s;
    let p = |v| px(v, s);
    let t = p(1.).max(1);
    let hh = head_h(s);
    let l = layout(f, w, h, look.scroll, m, fonts);
    let mut c = Canvas::new(w, h);
    let solid = look.over || look.peek;
    c.fill(Rect::new(0, 0, w, h), if look.over { th.lit } else { th.panel }, if solid { 255 } else { m.alpha });
    let line = if look.over {
        th.green
    } else if look.hover {
        [0, 1, 2].map(|i| ((th.line[i] as u32 * 3 + th.green[i] as u32) / 4) as u8)
    } else {
        th.line
    };

    // title bar
    let ts = 19. * s;
    let ty = (hh - p(19.)) / 2;
    if let Some(edit) = &look.rename {
        let r = Rect::new(p(6.), p(5.), w - p(12.), hh - p(10.));
        c.fill(r, th.lit, 255);
        let shown = fonts.fit(edit, ts, r.w - p(20.));
        let tw = c.text(fonts, r.x + p(6.), ty, &shown, ts, th.green);
        c.fill(Rect::new(r.x + p(7.) + tw, r.y + p(4.), p(8.), r.h - p(8.)), th.green, 255);
    } else {
        for (i, r) in l.tabs.iter().enumerate() {
            let on = i == f.cur;
            // Deep inside a portal the end of the path matters most.
            let name = if f.tabs[i].at.is_some() { fonts.fit_end(&title(f, i), ts, r.w + 1) } else { fonts.fit(&title(f, i), ts, r.w + 1) };
            c.text(fonts, r.x, ty, &name, ts, if on { th.green } else { th.muted });
            if on && f.tabs.len() > 1 {
                c.fill(Rect::new(r.x, hh - p(3.), r.w, p(2.)), th.green, 255);
            }
        }
        if look.hover {
            let m = th.text;
            let (r, b) = (l.roll, p(10.));
            c.fill(Rect::new(r.x + (r.w - b) / 2, r.y + r.h / 2 - t, b, 2 * t), m, 255);
            if f.rolled {
                c.fill(Rect::new(r.x + r.w / 2 - t, r.y + (r.h - b) / 2, 2 * t, b), m, 255);
            }
            for k in -1..2 {
                c.fill(Rect::new(l.menu.x + (r.w - b) / 2, r.y + r.h / 2 + k * p(4.), b, t), m, 255);
            }
        } else if f.tab().plugin.is_none() {
            let n = format!("{:03}", f.tab().items.len());
            let nw = fonts.width(&n, 16. * s);
            c.text(fonts, w - p(11.) - nw, (hh - p(16.)) / 2, &n, 16. * s, th.muted);
        }
    }

    if h > hh {
        c.hline(t, hh - t, w - 2 * t, th.dim, t, true);
        c.clip = l.body;
        let tab = f.tab();
        let items = &tab.items;
        if l.cells.is_empty() {
            let n = if !tab.note.is_empty() {
                tab.note.as_str()
            } else if tab.plain() {
                "Empty. Drag icons here."
            } else if tab.plugin.is_some() {
                "Waiting for the plugin…"
            } else {
                "This folder is empty."
            };
            let n = fonts.fit(n, 18. * s, w - p(26.));
            c.text(fonts, p(13.), hh + p(16.), &n, 18. * s, th.muted);
        }
        if tab.plugin.is_some() {
            // Widest label and value next to a meter, so that all meters start and end together.
            let mut columns: Option<(i32, i32)> = None;
            for row in tab.rows.iter().filter(|r| r.meter.is_some()) {
                let a = fonts.width(&row.text, 18. * s);
                let b = fonts.width(&row.right, if row.right_color.is_empty() { 16. } else { 18. } * s);
                columns = Some(columns.map_or((a, b), |c| (c.0.max(a), c.1.max(b))));
            }
            for (i, (r, row)) in l.cells.iter().zip(&tab.rows).enumerate() {
                if let Some(hint) = &row.input {
                    let b = Rect::new(r.x + p(8.), r.y + p(2.), r.w - p(16.), r.h - p(6.));
                    c.fill(b, th.lit, if look.typing { 255 } else { 110 });
                    c.border(b, if look.typing { th.green } else { th.line }, t, true);
                    c.text(fonts, b.x + p(8.), b.y + p(3.), ">", 18. * s, th.green);
                    let room = b.w - p(44.);
                    let x = b.x + p(22.);
                    // Show the end of a long text, where typing happens.
                    let mut tail = look.input.as_str();
                    while fonts.width(tail, 18. * s) > room {
                        tail = &tail[tail.chars().next().map_or(0, char::len_utf8)..];
                    }
                    let w = c.text(fonts, x, b.y + p(3.), tail, 18. * s, th.title);
                    if look.typing {
                        c.fill(Rect::new(x + w + p(1.), b.y + p(4.), p(8.), b.h - p(8.)), th.green, 255);
                    } else if tail.is_empty() {
                        let hint = fonts.fit(hint, 18. * s, room);
                        c.text(fonts, x, b.y + p(3.), &hint, 18. * s, th.muted);
                    }
                    continue;
                }
                let mut left = 0;
                if let Some(path) = &row.path {
                    let nth = tab.rows[..i].iter().filter(|r| r.path.is_some()).count();
                    if look.typing && look.pick == nth {
                        c.fill(*r, th.lit, 255);
                        c.fill(Rect::new(r.x, r.y, p(3.), r.h), th.green, 255);
                    }
                    if let Some(m) = item(path).and_then(|l| l.img) {
                        c.image(r.x + p(12.), r.y + p(2.), p(18.), m);
                    }
                    left = p(26.);
                }
                if look.hot == Some(i) && (row.id.is_some() || row.path.is_some()) {
                    c.fill(*r, th.lit, 255);
                }
                let color = |name: &str, other| match name {
                    "accent" => th.green,
                    "muted" => th.muted,
                    "warn" => th.warn,
                    _ => other,
                };
                let ink = color(&row.color, th.text);
                if row.big {
                    match big_size(f, l.body.w, l.body.h, s, fonts) {
                        Big::Pixel(size) => {
                            let text = fonts.fit(&row.text, size, r.w - p(20.));
                            c.text(fonts, r.x + p(11.), r.y, &text, size, ink);
                        }
                        Big::Block(n) => {
                            let (nh, dots) = (block_h(n), row.digits == "dots");
                            let edge = if dots { (n / 10).max(1) } else { 0 };
                            let glyphs = blocks(&row.text).unwrap_or_default();
                            let across: usize = glyphs.iter().map(|g| g[0].len() + 1).sum();
                            for k in 0..5 {
                                let line = glyphs.iter().flat_map(|g| g[k as usize].bytes().chain([b'.']));
                                for (x, b) in line.enumerate().take(across.saturating_sub(1)) {
                                    let dot = Rect::new(r.x + p(12.) + x as i32 * n + edge, r.y + p(5.) + k * nh + edge, n - 2 * edge, nh - 2 * edge);
                                    if b == b'#' {
                                        c.fill(dot, ink, 255);
                                    } else if dots {
                                        c.fill(dot, th.lit, 255); // unlit
                                    }
                                }
                            }
                        }
                        Big::Ascii(across, down) => {
                            let glyphs = blocks(&row.text).unwrap_or_default();
                            for k in 0..5 * down {
                                let line: String = glyphs
                                    .iter()
                                    .zip(row.text.chars())
                                    .flat_map(|(g, own)| g[(k / down) as usize].chars().chain(['.']).map(move |b| (b, own)))
                                    .flat_map(|(b, own)| std::iter::repeat_n(if b != '#' { ' ' } else if row.digits == "self" { own } else { '#' }, across as usize))
                                    .collect();
                                c.text(fonts, r.x + p(12.), r.y + p(2. + k as f32 * ASCII_LINE), line.trim_end(), 18. * s, ink);
                            }
                        }
                    }
                    continue;
                }
                let small = row.right_color.is_empty();
                let rs = if small { 16. } else { 18. } * s;
                let top = r.y + if row.bar.is_some() { p(3.) } else { p(1.) } * !row.tight as i32;
                let rw = fonts.width(&row.right, rs);
                // A file's name matters more than where it is.
                let (mut right, mut rw) = (row.right.clone(), rw);
                if row.path.is_some() {
                    let free = r.w - p(36.) - left - fonts.width(row.text.trim_end(), 18. * s);
                    right = fonts.fit_end(&right, rs, free.max((r.w - left) / 4));
                    rw = fonts.width(&right, rs);
                }
                let name = fonts.fit(row.text.trim_end(), 18. * s, r.w - p(36.) - left - rw);
                c.text(fonts, r.x + p(12.) + left, top, &name, 18. * s, ink);
                c.text(fonts, r.x + r.w - p(12.) - rw, if small { top + p(2.) } else { top }, &right, rs, color(&row.right_color, th.muted));
                // The stretching part between the two texts.
                let cw = fonts.width("#", 18. * s * 10.) as f32 / 10.;
                let start = r.x + p(12.) + if let Some(m) = columns.filter(|_| row.meter.is_some()) { m.0 } else { fonts.width(&name, 18. * s) };
                let end = r.x + r.w - p(12.) - if let Some(m) = columns.filter(|_| row.meter.is_some()) { m.1 } else { rw };
                let room = ((end - start - p(16.)) as f32 / cw).floor().max(0.) as usize;
                if let Some(v) = row.meter.filter(|v| v.is_finite()) {
                    if room >= 6 {
                        let n = room - 2;
                        let full = (v.clamp(0., 1.) * n as f32).round() as usize;
                        let bar = format!("[{}{}]", "#".repeat(full), ".".repeat(n - full));
                        let x = end - p(8.) - (bar.len() as f32 * cw).ceil() as i32;
                        c.text(fonts, x, top, &bar, 18. * s, color(&row.right_color, th.green));
                    }
                } else if !row.fill.is_empty() {
                    let x = start + if row.text.is_empty() { 0 } else { p(8.) };
                    let end = end - if row.right.is_empty() { 0 } else { p(8.) };
                    let n = ((end - x) as f32 / cw).floor().max(0.) as usize;
                    let line: String = row.fill.chars().cycle().take(n).collect();
                    c.text(fonts, x, top, &line, 18. * s, th.line);
                }
                if let Some(b) = row.bar.filter(|b| b.is_finite()) {
                    let full = r.w - p(24.);
                    let y = r.y + r.h - p(5.);
                    c.fill(Rect::new(r.x + p(12.), y, full, p(2.).max(1)), th.dim, 255);
                    c.fill(Rect::new(r.x + p(12.), y, (full as f32 * b.clamp(0., 1.)) as i32, p(2.).max(1)), if ink == th.text { th.green } else { ink }, 255);
                }
            }
        }
        let (when_w, size_w) = (fonts.width("2026-12-21  16:04", 17. * s), fonts.width("9,999,999", 17. * s));
        let room = l.body.w - p(44.) - p(150.);
        let columns = (room >= when_w + size_w + p(28.), room >= size_w + p(12.));
        if let Some(last) = l.cells.last().filter(|_| tab.list && tab.plugin.is_none()) {
            let all: Vec<_> = items.iter().filter_map(|i| item(i)).filter(|i| i.name != "..").collect();
            let dirs = all.iter().filter(|i| i.ext == "folder").count();
            let total = all.iter().filter_map(|i| i.size).sum();
            let text = format!("{} file(s), {} dir(s), {}{}", all.len() - dirs, dirs, bytes(total), if total < 10_000_000 { " bytes" } else { "" });
            let text = fonts.fit(&text, 17. * s, last.w - p(24.));
            c.text(fonts, last.x + p(12.), last.y + last.h + p(1.), &text, 17. * s, th.muted);
        }
        for (i, (r, path)) in l.cells.iter().zip(items).enumerate() {
            if r.y + r.h < l.body.y || r.y > l.body.y + l.body.h {
                continue;
            }
            let Some(it) = item(path) else { continue };
            let (hot, sel) = (look.hot == Some(i), look.sel.as_deref() == Some(path));
            if hot || sel {
                c.fill(*r, th.lit, if sel { 255 } else { 150 });
            }
            if sel {
                c.border(*r, th.green, t, true);
            }
            let img = if hot { it.original.or(it.img) } else { it.img };
            let ink = if sel { th.title } else { th.text };
            if f.tab().list {
                if let Some(m) = img {
                    c.image(r.x + p(10.), r.y + p(2.), p(16.), m);
                }
                let (fs, y) = (17. * s, r.y + p(1.));
                let folder = it.ext == "folder";
                let name = if folder || ["", "lnk", "url", "system"].contains(&it.ext) { it.name.to_string() } else { format!("{}.{}", it.name, it.ext) };
                let mut end = r.x + r.w - p(12.);
                // Columns that do not fit are left out, the date first.
                if columns.0 {
                    c.text(fonts, end - when_w, y, it.when, fs, th.muted);
                    end -= when_w + p(16.);
                }
                if columns.1 {
                    let t = if folder { "<DIR>".to_string() } else { it.size.map(bytes).unwrap_or_default() };
                    let tw = fonts.width(&t, fs);
                    c.text(fonts, end - tw, y, &t, fs, if folder { th.green } else { th.muted });
                    end -= size_w + p(12.);
                }
                let x = r.x + p(32.);
                let name = fonts.fit(&name, fs, end - x);
                c.text(fonts, x, y, &name, fs, ink);
            } else {
                cell(&mut c, fonts, *r, &it, hot, m, ink);
            }
        }
        let max = l.max_scroll();
        if max > 0 {
            let bh = (l.body.h * l.body.h / l.content).max(p(16.));
            let by = l.body.y + (l.body.h - bh) * look.scroll / max;
            c.fill(Rect::new(w - p(5.), by, p(3.), bh), th.line, 255);
        }
        c.no_clip();
        if look.hover && !f.rolled {
            let g = p(14.);
            for y in 0..g {
                for x in (g - y)..g {
                    c.dot(w - g + x, h - g + y, th.line, 255);
                }
            }
        }
    }
    c.border(Rect::new(0, 0, w, h), line, t, !look.over);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tab;
    fn fence(n: usize, list: bool) -> Fence {
        let items = (0..n).map(|i| i.to_string()).collect();
        Fence { w: 300, h: 200, tabs: vec![Tab { list, items, ..Tab::new("a") }, Tab::new("b")], ..Default::default() }
    }
    #[test]
    fn hits_match_what_is_drawn() {
        let mut fonts = Fonts::new(None);
        for (s, list) in [(1., false), (1.25, false), (1.5, true)] {
            let f = fence(9, list);
            let (w, h) = (px(300., s), px(200., s));
            let l = layout(&f, w, h, 0, Metrics { s, icon: 48., alpha: 235 }, &mut fonts);
            let mid = |r: Rect| (r.x + r.w / 2, r.y + r.h / 2);
            let at = |r: Rect| l.hit(mid(r).0, mid(r).1, w, h, s);
            assert_eq!(at(l.tabs[1]), Hit::Tab(1));
            assert_eq!(at(l.roll), Hit::Roll);
            assert_eq!(at(l.menu), Hit::Menu);
            assert_eq!(at(l.cells[1]), Hit::Item(1));
            assert_eq!(l.hit(w - 2, h - 2, w, h, s), Hit::Side(1, 1));
            assert_eq!(l.hit(1, h / 2, w, h, s), Hit::Side(-1, 0));
            assert_eq!(l.hit(w / 2, 1, w, h, s), Hit::Side(0, -1));
            assert_eq!(l.hit(w - 8, 1, w, h, s), Hit::Side(1, -1));
            assert_eq!(l.hit(2, h - 10, w, h, s), Hit::Side(-1, 1));
            assert_eq!(l.hit(w / 2, 2, w, head_h(s), s), Hit::Head);
            assert_eq!(l.hit(2, 2, w, head_h(s), s), Hit::Side(-1, 0));
            assert!(l.max_scroll() > 0);
            let (x, y) = mid(l.cells[1]);
            assert_eq!(l.insert_at(x - 5, y - 5, list), 1);
            assert_eq!(l.insert_at(w, 99999, list), 9);
        }
    }
    #[test]
    fn sizes_read_like_dir() {
        assert_eq!([0, 999, 1234, 9_999_999, 50 << 20, 40 << 30].map(bytes), ["0", "999", "1,234", "9,999,999", "50 MB", "40 GB"]);
    }
    #[test]
    fn digits_grow_with_the_fence() {
        let mut fonts = Fonts::new(None);
        let rows: Vec<crate::plugins::Row> = serde_json::from_str(r#"[{"text":"18:28","big":true},{"text":"SUN","fill":".","right":"x"}]"#).unwrap();
        let f = Fence { tabs: vec![Tab { plugin: Some("p".into()), rows, ..Tab::new("p") }], ..Default::default() };
        let mut size = |w, h| big_size(&f, w, h - 36, 1., &mut fonts);
        assert_eq!(size(319, 143), Big::Pixel(64.));
        assert!(matches!(size(140, 800), Big::Pixel(n) if n < 64.));
        // ASCII from a certain size on, with more characters the bigger it gets
        assert_eq!(size(420, 215), Big::Ascii(3, 2));
        assert!(matches!((size(640, 260), size(1200, 500)), (Big::Ascii(a, _), Big::Ascii(b, _)) if a > 3 && b > a));
        for t in ["00:00", "12 59 PM", "07:38 AM", "24 46"] {
            assert!(blocks(t).unwrap().iter().all(|g| g.iter().all(|r| r.len() == g[0].len())));
        }
        for (look, w, h) in [("solid", 319, 143), ("dots", 900, 400), ("solid", 60, 60)] {
            let rows = serde_json::from_str(&format!(r#"[{{"text":"18:28","big":true,"digits":"{look}"}},{{"text":"SUN"}}]"#)).unwrap();
            let f = Fence { tabs: vec![Tab { plugin: Some("p".into()), rows, ..Tab::new("p") }], ..Default::default() };
            assert_eq!(matches!(big_size(&f, w, h - 36, 1., &mut fonts), Big::Block(_)), w > 100);
            let m = Metrics { s: 1., icon: 48., alpha: 235 };
            assert!(w < 100 || layout(&f, w, h, 0, m, &mut fonts).max_scroll() == 0);
            paint(&f, (w, h), &Look::default(), m, &crate::model::Accent::Pink.theme(), &mut fonts, |_| None);
        }
        assert!(blocks("12h").is_none()); // drawn with the pixel font instead
        let m = Metrics { s: 1., icon: 48., alpha: 235 };
        for (w, h) in [(319, 143), (700, 300), (1200, 500)] {
            assert_eq!(layout(&f, w, h, 0, m, &mut fonts).max_scroll(), 0);
        }
    }
    #[test]
    fn paints_at_odd_sizes() {
        let mut fonts = Fonts::new(None);
        let th = crate::model::Accent::Green.theme();
        for size in [(1, 1), (35, 35), (300, 35), (300, 200)] {
            let look = Look { hover: true, scroll: 40, ..Default::default() };
            let lab = |_: &str| Some(Label { name: "Name", ext: "pdf", size: Some(5), when: "2026-12-21  16:04", ..Default::default() });
            for (icon, list) in [(16., false), (64., false), (24., true)] {
                paint(&fence(20, list), size, &look, Metrics { s: 1.25, icon, alpha: 200 }, &th, &mut fonts, lab);
            }
            let rows = serde_json::from_str(r#"[{"text":"18:28","big":true},{"text":"a","bar":7,"id":"x"},{"right":"b","color":"warn","bar":-1},{"text":"C:","meter":0.5,"right":"5%"},{"fill":"-="},{"meter":9},{"input":"Search"},{"text":"a.txt","path":"C:\\a.txt","right":"C:\\very\\long"}]"#).unwrap();
            let mut f = fence(0, false);
            f.tabs[0] = Tab { plugin: Some("p".into()), rows, ..Tab::new("p") };
            paint(&f, size, &look, Metrics { s: 1., icon: 48., alpha: 200 }, &th, &mut fonts, lab);
        }
    }
}

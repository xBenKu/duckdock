//! Software drawing into premultiplied ARGB. No Windows code here.
use std::collections::HashMap;

pub const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

pub const DUCK: [&[u8; 16]; 14] = [
    b"................",
    b"......####......",
    b".....######.....",
    b".....###.###....",
    b".....########...",
    b".....######.....",
    b"......####......",
    b"#....######.....",
    b"##..#########...",
    b"#############...",
    b"####....#####...",
    b"####...######...",
    b".###########....",
    b"..#########.....",
];

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Square icon, premultiplied ARGB.
#[derive(Clone)]
pub struct Img {
    pub n: usize,
    pub px: Vec<u32>,
}

/// A drawn character: coverage from 0 to 255, row by row.
struct Glyph {
    x: i32,
    /// Bottom edge above the baseline.
    y: i32,
    w: usize,
    h: usize,
    advance: f32,
    bits: Vec<u8>,
}
pub struct Fonts {
    main: fontdue::Font,
    /// For characters that VT323 lacks. Read when the first one turns up, and drawn one by one.
    spare_file: Option<std::path::PathBuf>,
    spare: Option<ab_glyph::FontVec>,
    cache: HashMap<(char, u32), Glyph>,
}
impl Fonts {
    pub fn new(spare_file: Option<std::path::PathBuf>) -> Self {
        let main = fontdue::Font::from_bytes(include_bytes!("../assets/VT323-Regular.ttf") as &[u8], fontdue::FontSettings::default());
        Self { main: main.expect("bundled font"), spare_file, spare: None, cache: HashMap::new() }
    }
    fn glyph(&mut self, c: char, size: f32) -> &Glyph {
        let key = (c, size.to_bits());
        if !self.cache.contains_key(&key) {
            let g = if self.main.lookup_glyph_index(c) != 0 { None } else { self.spare_glyph(c, size * 0.72) };
            let g = g.unwrap_or_else(|| {
                let (m, bits) = self.main.rasterize(c, size);
                Glyph { x: m.xmin, y: m.ymin, w: m.width, h: m.height, advance: m.advance_width, bits }
            });
            self.cache.insert(key, g);
        }
        &self.cache[&key]
    }
    /// The spare face is proportionally larger than VT323, so callers ask for a smaller size.
    fn spare_glyph(&mut self, c: char, size: f32) -> Option<Glyph> {
        use ab_glyph::{Font, ScaleFont};
        if let Some(f) = self.spare_file.take() {
            self.spare = std::fs::read(f).ok().and_then(|b| ab_glyph::FontVec::try_from_vec(b).ok());
        }
        let f = self.spare.as_ref()?;
        let id = f.glyph_id(c);
        if id.0 == 0 {
            return None;
        }
        let scale = ab_glyph::PxScale::from(size * f.height_unscaled() / f.units_per_em()?);
        let advance = f.as_scaled(scale).h_advance(id);
        let Some(o) = f.outline_glyph(id.with_scale(scale)) else {
            return Some(Glyph { x: 0, y: 0, w: 0, h: 0, advance, bits: vec![] });
        };
        let b = o.px_bounds();
        let (w, h) = (b.width() as usize, b.height() as usize);
        let mut bits = vec![0; w * h];
        o.draw(|x, y, v| {
            if let Some(p) = bits.get_mut(y as usize * w + x as usize) {
                *p = (v * 255.).round().clamp(0., 255.) as u8;
            }
        });
        Some(Glyph { x: b.min.x as i32, y: -b.max.y as i32, w, h, advance, bits })
    }
    pub fn width(&mut self, s: &str, size: f32) -> i32 {
        s.chars().map(|c| self.glyph(c, size).advance).sum::<f32>().ceil() as i32
    }
    /// Shorten to fit `max` pixels, ending with an ellipsis.
    pub fn fit(&mut self, s: &str, size: f32, max: i32) -> String {
        if self.width(s, size) <= max {
            return s.into();
        }
        let mut t: Vec<char> = s.chars().collect();
        while t.pop().is_some() {
            let cut = t.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(&cut, size) <= max {
                return cut;
            }
        }
        String::new()
    }
    /// Shorten from the start, keeping the end: for paths.
    pub fn fit_end(&mut self, s: &str, size: f32, max: i32) -> String {
        if self.width(s, size) <= max {
            return s.into();
        }
        let dots = self.width("…", size);
        let mut tail = s;
        while !tail.is_empty() && self.width(tail, size) + dots > max {
            tail = &tail[tail.chars().next().map_or(0, char::len_utf8)..];
        }
        if tail.is_empty() { String::new() } else { format!("…{tail}") }
    }
    /// Break a label into at most two lines.
    pub fn wrap2(&mut self, s: &str, size: f32, max: i32) -> Vec<String> {
        if self.width(s, size) <= max {
            return vec![s.into()];
        }
        let mut first = String::new();
        for word in s.split_inclusive(' ') {
            let next = format!("{first}{word}");
            if self.width(next.trim_end(), size) > max {
                break;
            }
            first = next;
        }
        if first.is_empty() {
            for c in s.chars() {
                let next = format!("{first}{c}");
                if self.width(&next, size) > max {
                    break;
                }
                first = next;
            }
        }
        let rest = s[first.len()..].trim().to_string();
        let rest = self.fit(&rest, size, max);
        vec![first.trim_end().into(), rest]
    }
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
    pub clip: Rect,
}

fn over(dst: u32, src: [u32; 4]) -> u32 {
    // src = premultiplied a,r,g,b
    let inv = 255 - src[0];
    let ch = |s: u32, v: u32| (s + (v * inv + 127) / 255).min(255);
    ch(src[0], dst >> 24) << 24
        | ch(src[1], dst >> 16 & 255) << 16
        | ch(src[2], dst >> 8 & 255) << 8
        | ch(src[3], dst & 255)
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        Self { w, h, px: vec![0; (w * h) as usize], clip: Rect::new(0, 0, w, h) }
    }
    pub fn no_clip(&mut self) {
        self.clip = Rect::new(0, 0, self.w, self.h);
    }
    #[inline]
    pub fn dot(&mut self, x: i32, y: i32, c: Rgb, a: u32) {
        if a == 0 || !self.clip.has(x, y) || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.w + x) as usize;
        let m = |v: u8| v as u32 * a / 255;
        self.px[i] = over(self.px[i], [a, m(c[0]), m(c[1]), m(c[2])]);
    }
    pub fn fill(&mut self, r: Rect, c: Rgb, a: u32) {
        if a == 0 {
            return;
        }
        let k = self.clip;
        let (x0, x1) = (r.x.max(k.x).max(0), (r.x + r.w).min(k.x + k.w).min(self.w));
        let (y0, y1) = (r.y.max(k.y).max(0), (r.y + r.h).min(k.y + k.h).min(self.h));
        if x0 >= x1 {
            return;
        }
        let m = |v: u8| v as u32 * a / 255;
        let src = [a, m(c[0]), m(c[1]), m(c[2])];
        // Whole rows of the same colour below are common: blend once, then repeat the result.
        let mut last = (0u32, over(0, src));
        for y in y0..y1 {
            for p in &mut self.px[(y * self.w + x0) as usize..(y * self.w + x1) as usize] {
                if *p != last.0 {
                    last = (*p, over(*p, src));
                }
                *p = last.1;
            }
        }
    }
    pub fn hline(&mut self, x: i32, y: i32, w: i32, c: Rgb, t: i32, dashed: bool) {
        for i in 0..w {
            if !dashed || i / (3 * t) % 2 == 0 {
                for k in 0..t {
                    self.dot(x + i, y + k, c, 255);
                }
            }
        }
    }
    pub fn border(&mut self, r: Rect, c: Rgb, t: i32, dashed: bool) {
        self.hline(r.x, r.y, r.w, c, t, dashed);
        self.hline(r.x, r.y + r.h - t, r.w, c, t, dashed);
        for i in 0..r.h {
            if !dashed || i / (3 * t) % 2 == 0 {
                for k in 0..t {
                    self.dot(r.x + k, r.y + i, c, 255);
                    self.dot(r.x + r.w - 1 - k, r.y + i, c, 255);
                }
            }
        }
    }
    /// Draws one line of text with its box starting at `y`. Returns the width.
    pub fn text(&mut self, f: &mut Fonts, x: i32, y: i32, s: &str, size: f32, c: Rgb) -> i32 {
        let base = y + (size * 0.8).round() as i32;
        let mut pen = x as f32;
        for ch in s.chars() {
            let g = f.glyph(ch, size);
            let (gx, gy) = (pen.round() as i32 + g.x, base - g.y - g.h as i32);
            for (i, a) in g.bits.iter().enumerate().filter(|(_, a)| **a > 0) {
                self.dot(gx + (i % g.w) as i32, gy + (i / g.w) as i32, c, *a as u32);
            }
            pen += g.advance;
        }
        pen.ceil() as i32 - x
    }
    /// Nearest-neighbour when enlarging (keeps pixels square), averaging when shrinking.
    pub fn image(&mut self, x: i32, y: i32, size: i32, img: &Img) {
        let scaled;
        let img = if (size as usize) < img.n { scaled = shrink(img, size as usize); &scaled } else { img };
        for dy in 0..size {
            for dx in 0..size {
                let (px, py) = (x + dx, y + dy);
                if !self.clip.has(px, py) || px < 0 || py < 0 || px >= self.w || py >= self.h {
                    continue;
                }
                let s = img.px[dy as usize * img.n / size as usize * img.n + dx as usize * img.n / size as usize];
                if s >> 24 > 0 {
                    let i = (py * self.w + px) as usize;
                    self.px[i] = over(self.px[i], [s >> 24, s >> 16 & 255, s >> 8 & 255, s & 255]);
                }
            }
        }
    }
    pub fn duck(&mut self, x: i32, y: i32, size: i32, c: Rgb) {
        for dy in 0..size {
            for dx in 0..size {
                let (a, b) = ((dx * 16 / size) as usize, dy * 16 / size - 1);
                if (0..14).contains(&b) && DUCK[b as usize][a] == b'#' {
                    self.dot(x + dx, y + dy, c, 255);
                }
            }
        }
    }
}

pub fn shrink(img: &Img, n: usize) -> Img {
    let mut px = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let (x0, x1) = (x * img.n / n, ((x + 1) * img.n).div_ceil(n));
            let (y0, y1) = (y * img.n / n, ((y + 1) * img.n).div_ceil(n));
            let (mut s, mut c) = ([0u32; 4], 0);
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let p = img.px[yy * img.n + xx];
                    for (i, v) in s.iter_mut().enumerate() {
                        *v += p >> (24 - 8 * i) & 255;
                    }
                    c += 1;
                }
            }
            px.push(s.iter().fold(0, |a, v| a << 8 | (v + c / 2) / c));
        }
    }
    Img { n, px }
}

/// The dither used for covers on beats: 4x4 Bayer into a 3/3/2-bit palette.
pub fn pixelate(img: &Img, n: usize) -> Img {
    recolor(img, n, |c, k, _, _| {
        let q = |v: f32, levels: f32| {
            let step = 255. / levels;
            ((v / step + k * 0.55).round() * step).clamp(0., 255.) as u8
        };
        [q(c[0], 7.), q(c[1], 7.), q(c[2], 3.)]
    })
}
/// Brightness only, in five steps of one colour.
pub fn phosphor(img: &Img, n: usize, ramp: &[Rgb; 5]) -> Img {
    recolor(img, n, |c, k, lo, hi| {
        let v = if hi - lo < 12. { 0.7 } else { (lum(c) - lo) / (hi - lo) };
        ramp[(v * 4. + k * 0.8).round().clamp(0., 4.) as usize]
    })
}
fn lum(c: [f32; 3]) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}
fn recolor(img: &Img, n: usize, f: impl Fn([f32; 3], f32, f32, f32) -> Rgb) -> Img {
    let mut s = shrink(img, n);
    let un = |p: u32| {
        let a = (p >> 24).max(1) as f32;
        [p >> 16, p >> 8, p].map(|v| ((v & 255) as f32 * 255. / a).min(255.))
    };
    let solid = |p: u32| p >> 24 >= 110;
    let l: Vec<f32> = s.px.iter().filter(|p| solid(**p)).map(|p| lum(un(*p))).collect();
    let lo = l.iter().copied().fold(255., f32::min);
    let hi = l.iter().copied().fold(0., f32::max);
    for (i, p) in s.px.iter_mut().enumerate() {
        let k = BAYER[i / n % 4 * 4 + i % n % 4] as f32 / 16. - 0.5;
        *p = if solid(*p) {
            let c = f(un(*p), k, lo, hi);
            0xff00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
        } else {
            0
        };
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filling_matches_dot_by_dot() {
        for a in [1, 22, 110, 235, 255] {
            let (mut x, mut y) = (Canvas::new(20, 12), Canvas::new(20, 12));
            for (i, p) in x.px.iter_mut().enumerate() {
                *p = if i % 7 < 3 { 0xff10_2030 } else { 0 };
            }
            y.px.clone_from(&x.px);
            for c in [&mut x, &mut y] {
                c.clip = Rect::new(2, 1, 15, 9);
            }
            let r = Rect::new(-3, 3, 30, 5);
            x.fill(r, [200, 100, 50], a);
            for py in r.y..r.y + r.h {
                for px in r.x..r.x + r.w {
                    y.dot(px, py, [200, 100, 50], a);
                }
            }
            assert_eq!(x.px, y.px);
        }
    }
    #[test]
    fn the_spare_font_fills_gaps() {
        let mut f = Fonts::new(Some("C:\\Windows\\Fonts\\segoeui.ttf".into()));
        assert!(f.width("A", 16.) > 0 && f.spare_file.is_some()); // not read for ordinary text
        let mut c = Canvas::new(60, 30);
        assert!(c.text(&mut f, 5, 5, "ა", 24., [255; 3]) > 3);
        assert!(f.spare.is_some() && c.px.iter().any(|p| p >> 24 > 200));
    }
    #[test]
    fn text_is_shortened_to_fit() {
        let mut f = Fonts::new(None);
        let s = f.fit("Autodesk Inventor Professional", 15., 80);
        assert!(s.ends_with('…') && f.width(&s, 15.) <= 80);
        let w = f.wrap2("Żółć – Tom Clancy's Rainbow Six® Siege X", 15., 80);
        assert_eq!(w.len(), 2);
        assert!(w.iter().all(|l| f.width(l, 15.) <= 80));
    }
    #[test]
    fn pixelate_keeps_transparency() {
        let mut px = vec![0xffff_0000u32; 48 * 48];
        px[..48 * 24].fill(0);
        let p = pixelate(&Img { n: 48, px }, 24);
        assert_eq!((p.n, p.px[0], p.px[24 * 23] >> 24), (24, 0, 255));
    }
}

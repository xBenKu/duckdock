//! The wallpaper. All pictures share the same sky: the pond, and plain ones with or without the logo.
//! The pond: a slowly drifting sky, waves, and a duck that stays where it is.
//! The sky is the dither field of the KAWAIKAWA terminal wallpaper.
//! Same maths as `frame()` in mockups/src/app.js.
use crate::canvas::{DUCK, Rgb};
use crate::model::Scene;

/// 8x8 ordered dither, as thresholds from 0 to 63.
#[rustfmt::skip]
const DITHER: [u8; 64] = [
     0, 32,  8, 40,  2, 34, 10, 42,  48, 16, 56, 24, 50, 18, 58, 26,
    12, 44,  4, 36, 14, 46,  6, 38,  60, 28, 52, 20, 62, 30, 54, 22,
     3, 35, 11, 43,  1, 33,  9, 41,  51, 19, 59, 27, 49, 17, 57, 25,
    15, 47,  7, 39, 13, 45,  5, 37,  63, 31, 55, 23, 61, 29, 53, 21,
];
#[derive(Clone, Copy, PartialEq)]
pub struct Colors {
    pub bg: Rgb,
    pub far: Rgb,
    pub wave: Rgb,
    pub duck: Rgb,
    pub shade: Rgb,
}
pub struct Pond {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    /// Per dot: how much the middle is darkened, and the distance used by the round waves.
    fixed: Vec<(f32, f32)>,
    /// Horizontal middle of the round waves that `fixed` was made for.
    made_for: Option<(i32, i32, i32)>,
    sky: Vec<f32>,
    frames: u32,
    /// Everything besides the sky and water that decides the picture, as of the last frame.
    last: Option<(Colors, (i32, i32), Scene, (i32, bool, i32))>,
    shown: Vec<u32>,
    /// Rows that differ from the frame before: only these need to reach the screen.
    pub dirty: Vec<bool>,
}

/// DUCKDOCK in the style of the KAWAIKAWA logo: strokes two blocks wide, rows out of line.
const LOGO: [[&[u8; 7]; 5]; 5] = [
    [b"######.", b"##...##", b"##...##", b"##...##", b"######."], // D
    [b"##...##", b"##...##", b"##...##", b"##...##", b".#####."], // U
    [b".######", b"##.....", b"##.....", b"##.....", b".######"], // C
    [b"##..###", b"##.##..", b"####...", b"##.##..", b"##..###"], // K
    [b".#####.", b"##...##", b"##...##", b"##...##", b".#####."], // O
];
const WORD: [usize; 8] = [0, 1, 2, 3, 0, 4, 2, 3];
const ROW_SHIFT: [i32; 5] = [0, 0, 1, 0, 1];
/// From one letter to the next, in blocks.
const PITCH: i32 = 9;
/// Size of one logo block in dots: in the middle, and in the corner.
const BLOCK: (i32, i32) = (2, 3);
const SMALL: (i32, i32) = (1, 2);

const fn rgb(c: Rgb) -> u32 {
    0xff00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}
fn limit(x: i32, y: i32) -> f32 {
    (DITHER[((y & 7) << 3 | (x & 7)) as usize] as f32 + 0.5) / 64.
}
/// Sine with an error below 0.002. The sky needs one for every dot.
fn fast_sin(x: f32) -> f32 {
    use std::f32::consts::TAU;
    // Rounding through an integer lets the compiler work on several dots at once.
    let turns = x * (1. / TAU);
    // SAFETY: the arguments are phases of a few thousand at most.
    let whole: i32 = unsafe { (turns + 0.5f32.copysign(turns)).to_int_unchecked() };
    let x = x - whole as f32 * TAU;
    let y = 1.273_239_5 * x - 0.405_284_73 * x * x.abs();
    0.225 * (y * y.abs() - y) + y
}

/// What the duck is doing at `t`: breathing, blinking, flicking its tail. It never travels.
struct Idle {
    head: i32,
    blink: bool,
    tail: i32,
}
impl Idle {
    fn at(t: f32) -> Self {
        let flick = t % 11.3;
        Self {
            head: ((t * 1.1).sin() > 0.25) as i32,
            blink: t % 4.7 < 0.14 || (t % 14.1 > 0.3 && t % 14.1 < 0.44),
            tail: (flick < 0.9 && (flick * 14.).sin() > 0.) as i32,
        }
    }
    /// Is this dot part of the duck? `x`, `y` in dots from its top left, `s` dots per pixel.
    fn solid(&self, x: i32, y: i32, s: i32) -> bool {
        // The head sinks by one dot over the neck; the tail tip rises by one.
        let mut y = y;
        if y < 7 * s {
            y = (y - self.head).max(0);
        }
        if x < 2 * s && y < 10 * s {
            y += self.tail;
        }
        let (a, b) = (x.div_euclid(s), y.div_euclid(s));
        if !(0..16).contains(&a) || !(0..14).contains(&b) {
            return false;
        }
        DUCK[b as usize][a as usize] == b'#' || (self.blink && a == 8 && b == 3)
    }
}

impl Pond {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![0; w * h], fixed: vec![], made_for: None, sky: vec![0.; w * h], frames: 0, last: None, shown: vec![0; w * h], dirty: vec![true; h] }
    }

    /// Soft drifting blobs and diagonal waves, darker in the middle. Roughly 0 to 1.
    /// Sines of sums are split into tables per column and per row, which is many times faster.
    fn field(&mut self, t: f32, shift: (i32, i32)) {
        let (w, h) = (self.w as f32, self.h as f32);
        let mid = 0.5 + 0.25 * (t * 0.11).sin();
        // The centre drifts very slowly, so distances are redone only when it crosses a dot.
        let key = ((mid * w) as i32, shift.0, shift.1);
        if self.made_for != Some(key) {
            self.made_for = Some(key);
            self.fixed.clear();
            for y in 0..self.h {
                let v = (y as i32 - shift.1) as f32 / h;
                for x in 0..self.w {
                    let u = (x as i32 - shift.0) as f32 / w;
                    let (dx, dy) = (u - 0.5, v - 0.45);
                    let dark = 0.2 - 0.35 * (1. - (dx * dx * 2.2 + dy * dy * 4.5)).max(0.);
                    self.fixed.push((dark, (u - mid).hypot(v - 0.5) * 9.));
                }
            }
        }
        let cols: Vec<[f32; 3]> = (0..self.w)
            .map(|x| {
                let u = (x as i32 - shift.0) as f32 / w;
                let (s, c) = (u * 5.3 - t * 0.31).sin_cos();
                [0.16 * (u * 3.1 + t * 0.23).sin(), 0.112 * s, 0.112 * c]
            })
            .collect();
        for (y, row) in self.sky.chunks_exact_mut(self.w).enumerate() {
            let v = (y as i32 - shift.1) as f32 / h;
            let blob = (v * 2.4 - t * 0.17).cos();
            let (s, c) = (v * 5.3).sin_cos();
            let fixed = &self.fixed[y * self.w..];
            for ((out, k), (dark, r)) in row.iter_mut().zip(&cols).zip(fixed) {
                *out = k[0] * blob + k[1] * c + k[2] * s + 0.08 * fast_sin(r - t * 0.5) + dark;
            }
        }
    }

    /// Only the sky, with a logo in its dark middle or at the bottom left.
    fn plain(&mut self, t: f32, col: &Colors, shift: (i32, i32), scene: Scene) {
        let (bg, far, ink) = (rgb(col.bg), rgb(col.far), rgb(col.duck));
        for (y, (px, sky)) in self.px.chunks_exact_mut(self.w).zip(self.sky.chunks_exact(self.w)).enumerate() {
            Self::sky_row(px, sky, y as i32 - shift.1, shift.0, far, bg);
        }
        if scene == Scene::Clean {
            return;
        }
        let small = scene == Scene::Corner;
        let (bw, bh) = if small { SMALL } else { BLOCK };
        let width = WORD.len() as i32 * PITCH * bw;
        let (w, h) = (self.w as i32, self.h as i32);
        // The corner logo stays clear of the taskbar.
        let (left, top) = if small { (h * 3 / 100, h * 93 / 100 - 5 * bh) } else { ((w - width) / 2, h * 45 / 100 - 5 * bh / 2) };
        let (left, top) = (left + shift.0, top + shift.1);
        let mut block = |x: i32, y: i32| {
            for (x, y) in (y..y + bh).flat_map(|y| (x..x + bw).map(move |x| (x, y))) {
                if x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32 {
                    self.px[y as usize * self.w + x as usize] = ink;
                }
            }
        };
        for row in 0..5 {
            // Now and then one row jumps aside for a moment, like on the original.
            let jump = t % 3.6 > 3.45 && (t / 3.6) as usize % 5 == row;
            let x0 = left + ROW_SHIFT[row] + if jump { bw * 3 / 2 } else { 0 };
            for (k, letter) in WORD.iter().enumerate() {
                for (c, _) in LOGO[*letter][row].iter().enumerate().filter(|(_, b)| **b == b'#') {
                    block(x0 + (k as i32 * PITCH + c as i32) * bw, top + row as i32 * bh);
                }
            }
        }
        if t % 1. < 0.5 {
            (0..4).for_each(|c| block(left + width + c * bw, top + 4 * bh)); // cursor
        }
    }

    /// Dots of the sky that are lit in one row.
    fn sky_row(px: &mut [u32], sky: &[f32], y: i32, shift: i32, far: u32, bg: u32) {
        let t: [f32; 8] = std::array::from_fn(|k| limit(k as i32 - shift, y));
        for (px, sky) in px.chunks_mut(8).zip(sky.chunks(8)) {
            for ((p, s), t) in px.iter_mut().zip(sky).zip(&t) {
                *p = if s > t { far } else { bg };
            }
        }
    }
    /// Draws the moment `t` and notes which rows changed.
    pub fn frame(&mut self, t: f32, col: &Colors, shift: (i32, i32), scene: Scene) {
        self.draw(t, col, shift, scene);
        for ((new, old), dirty) in self.px.chunks_exact(self.w).zip(self.shown.chunks_exact_mut(self.w)).zip(&mut self.dirty) {
            *dirty = new != old;
            if *dirty {
                old.copy_from_slice(new);
            }
        }
    }

    /// `shift` moves the whole picture by a few dots, against burn-in on OLED screens.
    fn draw(&mut self, t: f32, col: &Colors, shift: (i32, i32), scene: Scene) {
        let (w, h) = (self.w as f32, self.h as f32);
        let (bg, far, wave, body, shade) = (rgb(col.bg), rgb(col.far), rgb(col.wave), rgb(col.duck), rgb(col.shade));
        let s = (self.h as i32 / 34).max(3);
        let (dw, dh) = (16 * s, 14 * s);
        let hz = (h * 0.64) as i32;
        let wl = hz + s * 2;
        let dx = (w * 0.54) as i32 - dw / 2;
        let dy = wl - dh;
        let cx = (dx + dw / 2) as f32;
        let idle = Idle::at(t);

        // The sky changes slowly: every third frame is enough.
        let new_sky = self.frames % 3 == 0;
        if new_sky {
            self.field(t, shift);
        }
        self.frames = self.frames.wrapping_add(1);
        let jump = t % 3.6 > 3.45;
        let pose = match scene {
            Scene::Duck => (idle.head, idle.blink, idle.tail),
            Scene::Clean => (0, false, 0),
            Scene::Logo | Scene::Corner => (if jump { (t / 3.6) as i32 % 5 } else { -1 }, t % 1. < 0.5, 0),
        };
        let now = Some((*col, shift, scene, pose));
        let all = new_sky || now != self.last;
        self.last = now;
        if scene != Scene::Duck {
            if all {
                self.plain(t, col, shift, scene);
            }
            return;
        }
        let sway: Vec<f32> = (0..self.w).map(|x| (x as f32 * 0.09 + t * 0.5).sin() * 1.4).collect();

        let mut crest = vec![0f32; self.w];
        for yi in 0..self.h {
            let y = yi as i32 - shift.1;
            let row = &mut self.px[yi * self.w..(yi + 1) * self.w];
            let sky = &self.sky[yi * self.w..];
            if y < hz {
                if all {
                    Self::sky_row(row, sky, y, shift.0, far, bg);
                }
                continue;
            }
            let fy = y as f32;
            let q = (fy - hz as f32) / (h - hz as f32);
            let swing = ((fy * 0.8 + t * 2.4).sin() * (1.2 + q * 3.)).round() as i32;
            let line = fy * 1.1 / (1. + q * 2.) - t * 1.5;
            crest.iter_mut().zip(&sway).for_each(|(c, s)| *c = fast_sin(line + s));
            let k: [f32; 8] = std::array::from_fn(|k| limit(k as i32 - shift.0, y));
            let rings = (y - wl) as f32 * 3.2;
            let mirror = if y >= wl { 2 * wl - y - 1 - dy } else { -1 };
            for (xi, p) in row.iter_mut().enumerate() {
                let x = xi as i32 - shift.0;
                let fx = x as f32;
                let mut a = sky[xi].max(-0.02) + 0.1; // waves stay visible under a dark sky
                let mut c = far;
                if crest[xi] > 0.72 {
                    let near = (1. - (fx - cx).abs() / w / 0.45).max(0.);
                    a += 0.16 + 0.2 * near * (1. - q * 0.5);
                    c = wave;
                }
                // rings where the duck touches the water
                let r = if (fx - cx).abs() < w * 0.22 { (fx - cx).hypot(rings) } else { f32::MAX };
                if r > dw as f32 * 0.45 && r < w * 0.22 && fast_sin(r * 0.22 - t * 1.6) > 0.85 {
                    a += 0.5 * (1. - r / (w * 0.22));
                    c = wave;
                }
                if mirror >= 0 && (x + swing - dx) as u32 <= dw as u32 && idle.solid(x + swing - dx, mirror, s) {
                    a = 0.42 * (1. - q);
                    c = shade;
                }
                *p = if a > k[xi & 7] { c } else { bg };
            }
        }

        // duck
        for y in dy..wl {
            for x in dx..dx + dw {
                let (xi, yi) = (x + shift.0, y + shift.1);
                if xi < 0 || yi < 0 || xi >= self.w as i32 || yi >= self.h as i32 || !idle.solid(x - dx, y - dy, s) {
                    continue;
                }
                let a = 0.22 + 0.36 * ((x - dx) as f32 / dw as f32 + 1. - (y - dy) as f32 / dh as f32);
                self.px[yi as usize * self.w + xi as usize] = if a > limit(x, y) { body } else { bg };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ACCENTS, Accent, SCENES};
    const W: usize = 430;
    const H: usize = 180;
    /// A fingerprint of 400 frames. Speeding up the drawing must not change a single dot.
    fn print_of(scene: Scene, shift: (i32, i32)) -> u64 {
        let mut p = Pond::new(W, H);
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for i in 0..400 {
            p.frame(i as f32 * 0.066 + 3., &Accent::Green.pond(), shift, scene);
            for v in &p.px {
                h = (h ^ *v as u64).wrapping_mul(0x100_0000_01b3);
            }
        }
        h
    }
    #[test]
    fn unchanged_rows_really_are_unchanged() {
        for (_, scene) in SCENES {
            let mut p = Pond::new(W, H);
            let mut screen = vec![0; W * H];
            let mut skipped = 0;
            for i in 0..200 {
                p.frame(i as f32 * 0.066, &Accent::Green.pond(), (i / 90, 0), scene);
                for y in 0..H {
                    if p.dirty[y] {
                        screen[y * W..(y + 1) * W].copy_from_slice(&p.px[y * W..(y + 1) * W]);
                    } else {
                        skipped += 1;
                    }
                }
                assert_eq!(screen, p.px, "frame {i}");
            }
            assert!(skipped > 200 * H / 3);
        }
    }
    #[test]
    fn pictures_stay_exactly_the_same() {
        let now = [print_of(Scene::Duck, (0, 0)), print_of(Scene::Duck, (2, -1)), print_of(Scene::Logo, (0, 0)), print_of(Scene::Logo, (-2, 1))];
        assert_eq!(now, [8981703713597762664, 17345982720733911046, 12949941042550040821, 13737889363361130597]);
    }
    #[test]
    fn sky_and_water_both_move() {
        let frame = |t: f32| {
            let mut p = Pond::new(W, H);
            p.frame(t, &Accent::Green.pond(), (0, 0), Scene::Duck);
            p.px
        };
        let (a, b) = (frame(0.), frame(6.));
        let changed = |r: std::ops::Range<usize>| r.filter(|i| a[*i] != b[*i]).count();
        let hz = H * 64 / 100 * W;
        assert!(changed(0..hz) > 200 && changed(hz..W * H) > 200);
    }
    #[test]
    fn fast_sin_is_close() {
        for i in -5000..5000 {
            let x = i as f32 * 0.01;
            assert!((fast_sin(x) - x.sin()).abs() < 0.002, "{x}");
        }
    }
    #[test]
    fn the_duck_never_travels() {
        // Its outline may change by one dot at most, whatever the time.
        let s = 5;
        let edge = |t: f32| {
            let d = Idle::at(t);
            let dots: Vec<_> = (-3..20 * s).flat_map(|y| (-3..20 * s).map(move |x| (x, y))).filter(|(x, y)| d.solid(*x, *y, s)).collect();
            let (x, y) = (dots.iter().map(|d| d.0), dots.iter().map(|d| d.1));
            [x.clone().min(), x.max(), y.clone().min(), y.max()].map(Option::unwrap)
        };
        let first = edge(0.);
        for i in 0..2000 {
            let e = edge(i as f32 * 0.05);
            assert!((0..4).all(|k| (e[k] - first[k]).abs() <= 1), "{first:?} {e:?}");
        }
    }
    #[test]
    fn any_size_colour_and_shift_works() {
        for (w, h) in [(1, 1), (40, 300), (217, 91)] {
            let mut p = Pond::new(w, h);
            for (i, (_, a)) in ACCENTS.into_iter().enumerate() {
                for (_, scene) in SCENES {
                    p.frame(9999. + i as f32, &a.pond(), (3 - 3 * i as i32, i as i32 - 2), scene);
                }
            }
        }
    }
}

#[cfg(test)]
mod pictures {
    use super::*;
    use crate::model::{ACCENTS, SCENES};
    /// Writes every scene in every colour as raw dots.  cargo test pictures -- --ignored   (folder in DUCKDOCK_PICTURES)
    #[test]
    #[ignore]
    fn save() {
        let dir = std::path::PathBuf::from(std::env::var_os("DUCKDOCK_PICTURES").expect("DUCKDOCK_PICTURES"));
        for (_, a) in ACCENTS {
            for (_, s) in SCENES {
                let mut p = Pond::new(860, 360);
                p.frame(4., &a.pond(), (0, 0), s);
                std::fs::write(dir.join(format!("{a:?}-{s:?}.raw")), p.px.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod speed {
    use super::*;
    /// cargo test --release speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn frames() {
        for scene in [Scene::Duck, Scene::Logo] {
            let mut p = Pond::new(860, 360);
            let col = crate::model::Accent::Green.pond();
            let t = std::time::Instant::now();
            for i in 0..300 {
                p.frame(i as f32 * 0.066, &col, (0, 0), scene);
            }
            println!("{scene:?}: {:.2} ms per frame", t.elapsed().as_secs_f64() * 1000. / 300.);
        }
    }
}

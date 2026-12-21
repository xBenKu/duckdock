//! Shows the pond behind the desktop icons, one window per monitor, on its own thread.
use crate::model::{Accent, Scene, Wallpaper};
use crate::pond::Pond;
use crate::shell::{self, Desktop, Screen};
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const FRAME: Duration = Duration::from_millis(66);
/// Screen pixels per pond pixel at 100% scaling.
const DOT: f32 = 4.;

struct Pane {
    hwnd: HWND,
    pond: Pond,
    dot: i32,
    screen: Screen,
    phase: f32,
    covered: bool,
    /// One tall picture row per screen row, so scanlines can be drawn between dots.
    rows: Vec<u32>,
}

pub type Settings = (Wallpaper, Accent, Scene);

pub fn start(first: Settings) -> Sender<Settings> {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(rx, first));
    tx
}

fn run(rx: Receiver<Settings>, (mut mode, mut accent, mut scene): Settings) {
    let start = Instant::now();
    let mut panes: Vec<Pane> = vec![];
    let mut desk: Option<Desktop> = None;
    let mut known: Vec<Screen> = vec![];
    let mut check = Instant::now() - Duration::from_secs(9);
    let mut redraw = true;
    loop {
        let wait = if mode == Wallpaper::Animated && panes.iter().any(|p| !p.covered) { FRAME } else { Duration::from_millis(if desk.is_none() && mode != Wallpaper::Off { 50 } else { 300 }) };
        let began = Instant::now();
        pump();

        // At sign-in the desktop may not be there yet.
        if check.elapsed() > Duration::from_millis(700) || (desk.is_none() && mode != Wallpaper::Off) {
            check = Instant::now();
            let now = if mode == Wallpaper::Off { vec![] } else { shell::screens() };
            let found = Desktop::find();
            let lost = panes.iter().any(|p| unsafe { !IsWindow(Some(p.hwnd)).as_bool() });
            if now != known || found != desk || lost {
                for p in panes.drain(..) {
                    unsafe {
                        let _ = DestroyWindow(p.hwnd);
                    }
                }
                desk = found;
                if let Some(d) = desk {
                    panes = now.iter().enumerate().filter_map(|(i, s)| open(d, *s, i)).collect();
                    known = now;
                }
                redraw = true;
            }
            let locked = locked();
            let windows = if locked || panes.is_empty() || mode != Wallpaper::Animated { vec![] } else { solid_windows() };
            for p in &mut panes {
                let was = p.covered;
                p.covered = locked || covered(p.screen.work, &windows);
                redraw |= was && !p.covered;
            }
        }

        if redraw || mode == Wallpaper::Animated {
            // Still mode keeps one fixed moment of the same scene.
            let t = if mode == Wallpaper::Animated { start.elapsed().as_secs_f32() % 36000. } else { 4. };
            let col = accent.pond();
            let shift = drift(start.elapsed().as_secs() / 60);
            for p in &mut panes {
                if !p.covered || redraw {
                    p.pond.frame(t + p.phase, &col, shift, scene);
                    show(p, redraw);
                }
            }
            redraw = false;
        }

        match rx.recv_timeout(wait.saturating_sub(began.elapsed())) {
            Ok(new) => {
                (mode, accent, scene) = new;
                redraw = true;
                check = Instant::now() - Duration::from_secs(9);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn open(d: Desktop, s: Screen, i: usize) -> Option<Pane> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?.into();
        let class = w!("DuckdockPond");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class,
            ..Default::default()
        });
        // Ask Explorer for the layered desktop, so there is room behind the icons.
        SendMessageTimeoutW(d.progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
        let mut p = POINT { x: s.full.0, y: s.full.1 };
        let _ = ScreenToClient(d.progman, &mut p);
        let (w, h) = (s.full.2, s.full.3);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class,
            w!("DUCKDOCK wallpaper"),
            WS_CHILD,
            p.x,
            p.y,
            w,
            h,
            Some(d.progman),
            None,
            Some(inst),
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        // Directly behind the icons, in front of any other wallpaper.
        let _ = SetWindowPos(hwnd, Some(d.view), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let dot = (DOT * s.scale).round() as i32;
        let pond = Pond::new((w + dot - 1) as usize / dot as usize, (h + dot - 1) as usize / dot as usize);
        Some(Pane { hwnd, pond, dot, screen: s, phase: i as f32 * 41., covered: false, rows: vec![] })
    }
}

/// A step of one dot per minute, against burn-in on OLED screens.
fn drift(minute: u64) -> (i32, i32) {
    let walk = |m: u64| (m % 8) as i32 - 2 * (m % 8).saturating_sub(4) as i32 - 2;
    (walk(minute), walk(minute / 8))
}

/// Unchanged rows are already on the screen. `all` draws them anyway.
fn show(p: &mut Pane, all: bool) {
    let w = p.pond.w as i32;
    let dc = unsafe { GetDC(Some(p.hwnd)) };
    let mut y = 0;
    while y < p.pond.h {
        if !all && !p.pond.dirty[y] {
            y += 1;
            continue;
        }
        let from = y;
        while y < p.pond.h && (all || p.pond.dirty[y]) {
            y += 1;
        }
        band(p, dc, w, from, y);
    }
    unsafe {
        ReleaseDC(Some(p.hwnd), dc);
    }
}
/// Copies the rows `from..to` of the picture to the screen.
fn band(p: &mut Pane, dc: HDC, w: i32, from: usize, to: usize) {
    let (top, h) = (from as i32 * p.dot, (to - from) as i32 * p.dot);
    p.rows.resize((w * h) as usize, 0);
    for (y, row) in p.rows.chunks_exact_mut(w as usize).enumerate() {
        let y = y + top as usize;
        let from = y / p.dot as usize * w as usize;
        let src = &p.pond.px[from..from + w as usize];
        if y % 3 == 2 {
            // every third screen row at about 65% brightness
            row.iter_mut().zip(src).for_each(|(d, s)| *d = (s >> 1 & 0x7f7f7f) + (s >> 3 & 0x1f1f1f));
        } else {
            row.copy_from_slice(src);
        }
    }
    unsafe {
        SetStretchBltMode(dc, COLORONCOLOR);
        let bits = Some(p.rows.as_ptr() as *const c_void);
        StretchDIBits(dc, 0, top, w * p.dot, h, 0, 0, w, h, bits, &shell::bitmap_info(w, h), DIB_RGB_COLORS, SRCCOPY);
    }
}

/// True while the lock screen or a Windows security prompt is in front: nobody sees the desktop.
fn locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::*;
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(d) => {
                let _ = CloseDesktop(d);
                false
            }
            Err(_) => true,
        }
    }
}

/// Places of all open windows that nothing shines through.
fn solid_windows() -> Vec<RECT> {
    unsafe extern "system" fn each(h: HWND, all: LPARAM) -> windows::core::BOOL {
        unsafe {
            let all = &mut *(all.0 as *mut Vec<RECT>);
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return true.into();
            }
            // Browsers are layered too, but say that they are opaque.
            let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let (mut alpha, mut flags) = (0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let mut opaque = || GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)).is_ok() && flags == LWA_ALPHA && alpha == 255;
            if style & WS_EX_TRANSPARENT.0 != 0 || style & WS_EX_LAYERED.0 != 0 && !opaque() {
                return true.into();
            }
            // Windows of closed apps and other virtual desktops count as visible, but are cloaked.
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            let mut name = [0u16; 32];
            let n = GetClassNameW(h, &mut name) as usize;
            // The frame without its invisible edges.
            let mut r = RECT::default();
            if cloaked == 0
                && !["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&name[..n]).as_str())
                && DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).is_ok()
            {
                all.push(r);
            }
            true.into()
        }
    }
    let mut all: Vec<RECT> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all
}
/// True when these windows leave nothing of the area free, such as a game or a maximized program.
fn covered((x, y, w, h): (i32, i32, i32, i32), windows: &[RECT]) -> bool {
    let mut free = vec![RECT { left: x, top: y, right: x + w, bottom: y + h }];
    for c in windows {
        free = free
            .into_iter()
            .flat_map(|f| {
                let (l, t, r, b) = (f.left.max(c.left), f.top.max(c.top), f.right.min(c.right), f.bottom.min(c.bottom));
                if l >= r || t >= b {
                    return vec![f];
                }
                // What is left above, below, and on both sides.
                [RECT { bottom: t, ..f }, RECT { top: b, ..f }, RECT { left: f.left, top: t, right: l, bottom: b }, RECT { left: r, top: t, right: f.right, bottom: b }]
                    .into_iter()
                    .filter(|q| q.left < q.right && q.top < q.bottom)
                    .collect()
            })
            .collect();
        if free.is_empty() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_cover_a_monitor_together() {
        let w = |left, top, right, bottom| super::RECT { left, top, right, bottom };
        let covered = |l: &[super::RECT]| super::covered((100, 0, 1000, 500), l);
        assert!(!covered(&[]));
        assert!(covered(&[w(0, 0, 2000, 900)]));
        assert!(covered(&[w(100, 0, 600, 500), w(600, 0, 1100, 500)]));
        assert!(!covered(&[w(100, 0, 600, 500), w(601, 0, 1100, 500)])); // one column is enough
        assert!(!covered(&[w(-900, 0, 100, 500), w(300, 100, 500, 200)]));
        assert!(covered(&[w(300, 100, 500, 200), w(100, 0, 1100, 150), w(100, 150, 1100, 500)]));
    }
    #[test]
    #[ignore = "a measurement, not a check"]
    fn cost_of_looking_at_windows() {
        let t = std::time::Instant::now();
        let n = (0..200).map(|_| super::solid_windows().len()).last();
        println!("{n:?} windows, {:.3} ms", t.elapsed().as_secs_f64() * 5.);
        println!("{:?}", super::solid_windows());
    }
    #[test]
    fn drift_is_slow_and_small() {
        for m in 0..500 {
            let (a, b) = (super::drift(m), super::drift(m + 1));
            assert!((a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1);
            assert!(a.0.abs() <= 2 && a.1.abs() <= 2);
        }
    }
}

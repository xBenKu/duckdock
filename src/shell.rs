//! Everything that touches Windows Explorer: the desktop window, items, icons, menus.
use crate::canvas::{Canvas, Rect, Img};
use crate::model::Item;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{CF_HDROP, IDropTarget, ReleaseStgMedium};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Desktop {
    pub progman: HWND,
    /// Holds the icons. Fences are its children, so Win+D keeps them visible.
    pub view: HWND,
    pub list: HWND,
}
impl Desktop {
    pub fn find() -> Option<Self> {
        unsafe {
            let progman = FindWindowW(w!("Progman"), None).ok()?;
            let view = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok()?;
            let list = FindWindowExW(Some(view), None, w!("SysListView32"), None).ok()?;
            Some(Self { progman, view, list })
        }
    }
    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.view)).as_bool() }
    }
    pub fn show_icons(&self, on: bool) {
        unsafe {
            if IsWindowVisible(self.list).as_bool() != on {
                let _ = ShowWindowAsync(self.list, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
    /// Screen position to a position inside the icon window.
    pub fn local(&self, x: i32, y: i32) -> (i32, i32) {
        let mut p = POINT { x, y };
        unsafe {
            let _ = ScreenToClient(self.view, &mut p);
        }
        (p.x, p.y)
    }
}

fn reg_dword(key: PCWSTR, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut n))
    };
    (r == ERROR_SUCCESS).then_some(v)
}
/// False when the user turned desktop icons off in Windows itself.
pub fn user_wants_icons() -> bool {
    reg_dword(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), "HideIcons") != Some(1)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Screen {
    pub full: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
    pub scale: f32,
    pub primary: bool,
}
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut i).as_bool() {
                let r = |r: RECT| (r.left, r.top, r.right - r.left, r.bottom - r.top);
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                (*(out.0 as *mut Vec<Screen>)).push(Screen {
                    full: r(i.rcMonitor),
                    work: r(i.rcWork),
                    scale: dx as f32 / 96.,
                    primary: i.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        true.into()
    }
    let mut v: Vec<Screen> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

unsafe fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

/// Special icons such as the Recycle Bin: (id, shown unless turned off in Windows).
const SPECIAL: [(&str, bool); 4] = [
    ("{645FF040-5081-101B-9F08-00AA002F954E}", true),
    ("{20D04FE0-3AEA-1069-A2D8-08002B30309D}", false),
    ("{59031A47-3F72-44A7-89C5-5595FE6B30EE}", false),
    ("{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", false),
];

/// Your own desktop folder first, then the one shared by all users.
fn desktop_dirs() -> Option<Vec<String>> {
    // Lets tests use an invented desktop.
    #[cfg(debug_assertions)]
    if let Some(d) = std::env::var_os("DUCKDOCK_DESKTOP") {
        return Some(vec![d.to_string_lossy().into_owned()]);
    }
    let get = |id| unsafe { Some(take(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?)) };
    Some(vec![get(&FOLDERID_Desktop)?, get(&FOLDERID_PublicDesktop)?])
}
pub fn desktop_dir() -> Option<String> {
    desktop_dirs()?.into_iter().next()
}

/* ---------- drag and drop ---------- */
pub fn data_object(path: &str) -> Option<IDataObject> {
    unsafe {
        let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        i.BindToHandler(None, &BHID_DataObject).ok()
    }
}
/// What Explorer itself would use for a drop on this folder.
pub fn drop_target(dir: &str) -> Option<IDropTarget> {
    unsafe {
        let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dir), None).ok()?;
        i.BindToHandler(None, &BHID_SFUIObject).ok()
    }
}
/// Paths of the dragged files. Empty for other things, such as a picture from a browser.
pub fn paths_of(d: &IDataObject) -> Vec<String> {
    let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let mut out = vec![];
    unsafe {
        if let Ok(mut m) = d.GetData(&f) {
            let h = HDROP(m.u.hGlobal.0);
            for i in 0..DragQueryFileW(h, u32::MAX, None) {
                let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                out.push(String::from_utf16_lossy(&b[..n]));
            }
            ReleaseStgMedium(&mut m);
        }
    }
    out
}

/// Everything on the desktop, or None if a folder could not be read just now.
/// Only sorting needs to know where a shortcut leads, and finding out is most of the work,
/// so it is left empty for items that have a place already.
pub fn scan(placed: &HashSet<&str>) -> Option<Vec<Item>> {
    let mut out = vec![];
    for dir in desktop_dirs()? {
        for e in std::fs::read_dir(dir).ok()? {
            use std::os::windows::fs::MetadataExt;
            let e = e.ok()?;
            let Ok(meta) = e.metadata() else { continue };
            if meta.file_attributes() & 6 != 0 {
                continue; // hidden or system, such as desktop.ini
            }
            let p = e.path();
            let file = e.file_name().to_string_lossy().into_owned();
            let (name, ext) = if meta.is_dir() {
                (file, "folder".into())
            } else {
                let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                (stem, p.extension().unwrap_or_default().to_string_lossy().to_lowercase())
            };
            let path = p.to_string_lossy().into_owned();
            let target = match ext.as_str() {
                _ if placed.contains(path.as_str()) => String::new(),
                "lnk" => link_target(&path).unwrap_or_default(),
                "url" => std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default(),
                _ => String::new(),
            };
            let name = name.trim_end_matches(" — skrót").trim_end_matches(" - Shortcut").trim().to_string();
            let size = (!meta.is_dir()).then_some(meta.len());
            out.push(Item { path, name, ext, target: target.to_lowercase(), size, when: local_time(meta.last_write_time()) });
        }
    }
    for (id, default) in SPECIAL {
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel");
        if reg_dword(key, id).map_or(default, |v| v == 0) {
            let path = format!("::{id}");
            let name = display_name(&path).unwrap_or_else(|| "?".into());
            out.push(Item { path, name, ext: "system".into(), ..Default::default() });
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    Some(out)
}
/// A file time as `2026-12-21  16:04` on this computer's clock.
fn local_time(t: u64) -> String {
    let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut s) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if t == 0 || FileTimeToSystemTime(&f, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut s).is_err() {
            return String::new();
        }
    }
    format!("{}-{:02}-{:02}  {:02}:{:02}", s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute)
}
/// Contents of a portal's folder: folders first. None if it cannot be read just now.
pub fn list_folder(dir: &str) -> Option<Vec<Item>> {
    use std::os::windows::fs::MetadataExt;
    const MAX: usize = 1000;
    let mut out = vec![];
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if meta.file_attributes() & 6 != 0 {
            continue;
        }
        let (p, file) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let (name, ext) = match (meta.is_dir(), p.extension()) {
            (true, _) => (file, "folder".into()),
            (_, Some(x)) => (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), x.to_string_lossy().to_lowercase()),
            _ => (file, String::new()),
        };
        out.push(Item { path: p.to_string_lossy().into_owned(), name, ext, target: String::new(), size: (!meta.is_dir()).then_some(meta.len()), when: local_time(meta.last_write_time()) });
    }
    out.sort_by_cached_key(|i| (i.ext != "folder", i.name.to_lowercase()));
    if out.len() > MAX {
        let name = format!("… and {} more. Open the folder to see all.", out.len() - MAX);
        out.truncate(MAX);
        out.push(Item { path: dir.into(), name, ..Default::default() });
    }
    Some(out)
}
/// Asks for a folder with the usual Windows dialog.
pub fn pick_folder(owner: HWND) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.SetTitle(w!("Choose a folder to show in a fence")).ok()?;
        d.Show(Some(owner)).ok()?;
        Some(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?))
    }
}

/// Cheap check for "did the desktop change?".
pub fn fingerprint() -> Option<Vec<(std::ffi::OsString, u64)>> {
    use std::os::windows::fs::MetadataExt;
    let mut v = vec![];
    for dir in desktop_dirs()? {
        for e in std::fs::read_dir(dir).ok()? {
            // Windows hands out the time together with the name, so it costs nothing extra.
            let e = e.ok()?;
            v.push((e.file_name(), e.metadata().map_or(0, |m| m.last_write_time())));
        }
    }
    v.sort();
    Some(v)
}
fn display_name(path: &str) -> Option<String> {
    unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        Some(take(it.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?))
    }
}
fn link_target(path: &str) -> Option<String> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]))
    }
}

pub fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}
pub fn icon(path: &str, n: i32) -> Option<Img> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let bmp = f.GetImage(SIZE { cx: n, cy: n }, SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT).ok()?;
        let mut px = vec![0u32; (n * n) as usize];
        let mut bi = bitmap_info(n, n);
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bmp, 0, n as u32, Some(px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        if lines == 0 {
            return None;
        }
        if px.iter().all(|p| p >> 24 == 0) {
            px.iter_mut().for_each(|p| *p |= 0xff00_0000); // icon without transparency
        }
        Some(Img { n: n as usize, px })
    }
}

/// Windows keeps freed memory for later use, also what it needed itself to find icons.
pub fn give_back_memory() {
    use windows::Win32::System::Memory::*;
    unsafe {
        let info = [1u32, 0]; // version and flags
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&info as *const _ as *const _), size_of_val(&info));
        if let Ok(h) = GetProcessHeap() {
            HeapCompact(h, HEAP_FLAGS(0));
        }
    }
}

/// Put a picture into a layered window that is already sized.
/// `at` also moves it, in one step with the new picture, so nothing flickers while resizing.
pub fn present(hwnd: HWND, c: &Canvas, alpha: u8, at: Option<(i32, i32)>) {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(Some(dc), &bitmap_info(c.w, c.h), DIB_RGB_COLORS, &mut bits, None, 0) {
            std::ptr::copy_nonoverlapping(c.px.as_ptr(), bits as *mut u32, c.px.len());
            let old = SelectObject(dc, bmp.into());
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let drawn = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                at.map(|(x, y)| POINT { x, y }).as_ref().map(|p| p as *const _),
                Some(&SIZE { cx: c.w, cy: c.h }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if let Err(e) = drawn {
                eprintln!("could not draw a fence: {e}");
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
}

/// The rectangle drawn on the desktop. Its picture is kept while it changes size: the inside stays
/// the same everywhere, so only the edges are drawn again. That makes a big one as light as a small one.
pub struct Band {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
    /// What was drawn over the inside last time.
    drawn: Vec<Rect>,
    inside: u32,
}
impl Band {
    pub fn new(w: i32, h: i32, inside: u32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bitmap_info(w, h), DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let bits = bits as *mut u32;
            std::slice::from_raw_parts_mut(bits, (w * h) as usize).fill(inside);
            Some(Self { dc, bmp, old: SelectObject(dc, bmp.into()), bits, w, h, drawn: vec![], inside })
        }
    }
    pub fn fits(&self, w: i32, h: i32, inside: u32) -> bool {
        w <= self.w && h <= self.h && inside == self.inside
    }
    /// `t` = thickness of the dashed edge. `label` is drawn at its place first.
    pub fn show(&mut self, hwnd: HWND, at: (i32, i32), (w, h): (i32, i32), edge: u32, t: i32, label: Option<(&Canvas, i32, i32)>) {
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let (all, inside) = (self.w, self.inside);
        unsafe {
            let _ = GdiFlush(); // Windows may still be reading the picture
            let px = std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize);
            for r in self.drawn.drain(..) {
                for y in r.y..r.y + r.h {
                    px[(y * all + r.x) as usize..(y * all + r.x + r.w) as usize].fill(inside);
                }
            }
            if let Some((c, x, y)) = label {
                let r = Rect::new(x, y, c.w.min(w - x).max(0), c.h.min(h - y).max(0));
                for k in 0..r.h {
                    let (to, from) = (((y + k) * all + x) as usize, (k * c.w) as usize);
                    px[to..to + r.w as usize].copy_from_slice(&c.px[from..from + r.w as usize]);
                }
                self.drawn.push(r);
            }
            let t = t.min(w).min(h);
            for (i, r) in [Rect::new(0, 0, w, t), Rect::new(0, h - t, w, t), Rect::new(0, 0, t, h), Rect::new(w - t, 0, t, h)].into_iter().enumerate() {
                for y in r.y..r.y + r.h {
                    for x in r.x..r.x + r.w {
                        if (if i < 2 { x } else { y }) / (3 * t) % 2 == 0 {
                            px[(y * all + x) as usize] = edge;
                        }
                    }
                }
                self.drawn.push(r);
            }
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let (to, size) = (POINT { x: at.0, y: at.1 }, SIZE { cx: w, cy: h });
            if let Err(e) = UpdateLayeredWindow(hwnd, None, Some(&to), Some(&size), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA) {
                eprintln!("could not draw the rectangle: {e}");
            }
        }
    }
}
impl Drop for Band {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Text on the clipboard, as one line.
pub fn clipboard_text(owner: HWND) -> Option<String> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let text = GetClipboardData(13).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let (p, n) = (GlobalLock(h) as *const u16, GlobalSize(h) / 2);
            if p.is_null() {
                return None;
            }
            let s = std::slice::from_raw_parts(p, n);
            let s = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(n)]);
            let _ = GlobalUnlock(h);
            Some(s.lines().next().unwrap_or_default().to_string())
        });
        let _ = CloseClipboard();
        text
    }
}

/// Open on another thread: some programs take seconds to answer.
pub fn open(path: &str) {
    let path = if path.starts_with("::") { format!("shell:{path}") } else { path.to_string() };
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dir = std::path::Path::new(&path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        ShellExecuteW(None, None, &HSTRING::from(path), None, &HSTRING::from(dir), SW_SHOWNORMAL);
        CoUninitialize();
    });
}

thread_local!(static MENU: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) });
/// Lets "Send to" and "Open with" fill in their submenus.
pub fn menu_message(msg: u32, w: WPARAM, l: LPARAM) -> bool {
    let m = MENU.with(|m| m.borrow().clone());
    m.is_some_and(|m| unsafe { m.HandleMenuMsg(msg, w, l).is_ok() })
}
/// The same right-click menu that Explorer shows.
pub fn context_menu(owner: HWND, path: &str, x: i32, y: i32) -> Result<()> {
    unsafe {
        let mut full: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(path), None, &mut full, 0, None)?;
        let r = (|| {
            let mut last = std::ptr::null_mut();
            let folder: IShellFolder = SHBindToParent(full, Some(&mut last))?;
            let cm: IContextMenu = folder.GetUIObjectOf(owner, &[last as *const _], None)?;
            let menu = CreatePopupMenu()?;
            cm.QueryContextMenu(menu, 0, 1, 0x7fff, CMF_NORMAL).ok()?;
            MENU.with(|m| *m.borrow_mut() = cm.cast().ok());
            let _ = SetForegroundWindow(owner);
            let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, owner, None);
            MENU.with(|m| *m.borrow_mut() = None);
            let _ = DestroyMenu(menu);
            if cmd.0 > 0 {
                let verb = (cmd.0 - 1) as usize;
                let info = CMINVOKECOMMANDINFO {
                    cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                    hwnd: owner,
                    lpVerb: PCSTR(verb as *const u8),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                cm.InvokeCommand(&info)?;
            }
            Ok(())
        })();
        CoTaskMemFree(Some(full as *const c_void));
        r
    }
}

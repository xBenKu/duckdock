//! Dragging files between fences, portals, Explorer and other programs.
//!
//! Moving an icon between ordinary fences only changes which fence lists it. Everything that
//! touches files is handed to the folder's own Windows drop target, so conflicts, progress,
//! Ctrl/Shift and undo work exactly as they do in Explorer. Nothing here deletes a file.
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;

/// What letting go here would do.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum To {
    Nothing,
    /// Only change the fence that lists these desktop items.
    Keep,
    /// Let Windows move or copy into this folder.
    Dir(String),
}
#[derive(Default)]
struct Over {
    data: Option<IDataObject>,
    paths: Vec<String>,
    /// The folder under the mouse and its Windows drop target.
    inner: Option<(String, IDropTarget)>,
    tab: Option<(usize, Instant)>,
    helper: Option<IDropTargetHelper>,
}
/// Files on their way to the desktop, and the place they were dropped at.
pub(super) struct Expect {
    names: Vec<String>,
    id: u32,
    tab: usize,
    at: usize,
    until: Instant,
}
thread_local! {
    static OVER: RefCell<Over> = RefCell::default();
    #[cfg(debug_assertions)]
    static SIM: RefCell<Option<(IDataObject, Option<u32>)>> = const { RefCell::new(None) };
}

#[implement(IDropTarget)]
struct Target(isize);

pub(super) fn register(h: HWND) {
    let t: IDropTarget = Target(h.0 as isize).into();
    if let Err(e) = unsafe { RegisterDragDrop(h, &t) } {
        eprintln!("this fence cannot take drops: {e}");
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let effect = unsafe { &mut *effect };
        let (hwnd, p) = (HWND(self.0 as *mut _), POINT { x: pt.x, y: pt.y });
        match (data.as_ref(), id_of(hwnd)) {
            (Some(d), Some(id)) => {
                let allowed = *effect;
                enter(id, d, keys, p, effect);
                let h: Option<IDropTargetHelper> = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
                if let Some(h) = &h {
                    unsafe {
                        let _ = h.DragEnter(hwnd, d, &p, if effect.0 == 0 { allowed } else { *effect });
                    }
                }
                OVER.with(|o| o.borrow_mut().helper = h);
            }
            _ => *effect = DROPEFFECT_NONE,
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let effect = unsafe { &mut *effect };
        let p = POINT { x: pt.x, y: pt.y };
        match id_of(HWND(self.0 as *mut _)) {
            Some(id) => over(id, keys, p, effect),
            None => *effect = DROPEFFECT_NONE,
        }
        if let Some(h) = OVER.with(|o| o.borrow().helper.clone()) {
            unsafe {
                let _ = h.DragOver(&p, *effect);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = OVER.with(|o| o.borrow_mut().helper.take()) {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        leave();
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let effect = unsafe { &mut *effect };
        let p = POINT { x: pt.x, y: pt.y };
        if let (Some(h), Some(d)) = (OVER.with(|o| o.borrow_mut().helper.take()), data.as_ref()) {
            unsafe {
                let _ = h.Drop(d, &p, *effect);
            }
        }
        match (data.as_ref(), id_of(HWND(self.0 as *mut _))) {
            (Some(d), Some(id)) => release(id, d, keys, p, effect),
            _ => {
                leave();
                *effect = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}
fn id_of(h: HWND) -> Option<u32> {
    with(|a| a.wins.iter().find(|w| w.hwnd == h).map(|w| w.id)).flatten()
}

fn enter(id: u32, data: &IDataObject, keys: MODIFIERKEYS_FLAGS, p: POINT, effect: &mut DROPEFFECT) {
    leave();
    OVER.with(|o| *o.borrow_mut() = Over { data: Some(data.clone()), paths: shell::paths_of(data), ..Default::default() });
    over(id, keys, p, effect);
}
fn over(id: u32, keys: MODIFIERKEYS_FLAGS, p: POINT, effect: &mut DROPEFFECT) {
    let allowed = *effect;
    *effect = DROPEFFECT_NONE;
    // Taken out while other programs' code runs, which may call back into here.
    let mut o = OVER.with(|o| std::mem::take(&mut *o.borrow_mut()));
    let to = with(|a| {
        a.drop_tab(id, p, &mut o.tab);
        a.drop_look(Some(id), p, &o.paths)
    })
    .unwrap_or(To::Nothing);
    let dir = if let To::Dir(d) = &to { Some(d) } else { None };
    let pt = POINTL { x: p.x, y: p.y };
    unsafe {
        if o.inner.as_ref().map(|i| &i.0) == dir {
            if let Some((_, t)) = &o.inner {
                *effect = allowed;
                if t.DragOver(keys, pt, effect).is_err() {
                    *effect = DROPEFFECT_NONE;
                }
            }
        } else {
            if let Some((_, t)) = o.inner.take() {
                let _ = t.DragLeave();
            }
            if let (Some(d), Some(data)) = (dir, &o.data)
                && let Some(t) = shell::drop_target(d)
            {
                *effect = allowed;
                if t.DragEnter(data, keys, pt, effect).is_ok() {
                    o.inner = Some((d.clone(), t));
                } else {
                    *effect = DROPEFFECT_NONE;
                }
            }
        }
    }
    if to == To::Keep {
        *effect = [DROPEFFECT_MOVE, DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|e| allowed.0 & e.0 != 0).unwrap_or(DROPEFFECT_NONE);
    }
    OVER.with(|s| *s.borrow_mut() = o);
}
fn leave() {
    let o = OVER.with(|o| std::mem::take(&mut *o.borrow_mut()));
    if let Some((_, t)) = o.inner {
        unsafe {
            let _ = t.DragLeave();
        }
    }
    with(|a| a.drop_look(None, POINT::default(), &[]));
}
fn release(id: u32, data: &IDataObject, keys: MODIFIERKEYS_FLAGS, p: POINT, effect: &mut DROPEFFECT) {
    let allowed = *effect;
    over(id, keys, p, effect); // make sure the folder is the one under the mouse now
    let mut o = OVER.with(|o| std::mem::take(&mut *o.borrow_mut()));
    let to = with(|a| a.drop_to(id, p, &o.paths)).unwrap_or(To::Nothing);
    *effect = DROPEFFECT_NONE;
    match (to, o.inner.take()) {
        (To::Keep, _) => {
            with(|a| a.keep(id, p, &o.paths));
            // Reported as "nothing": otherwise the source might delete its file after a "move".
        }
        (To::Dir(_), Some((_, t))) => {
            with(|a| a.expect(id, p, &o.paths));
            *effect = allowed;
            let pt = POINTL { x: p.x, y: p.y };
            if let Err(e) = unsafe { t.Drop(data, keys, pt, effect) } {
                eprintln!("drop: {e}");
                *effect = DROPEFFECT_NONE;
            }
        }
        (_, Some((_, t))) => unsafe {
            let _ = t.DragLeave();
        },
        _ => {}
    }
    with(|a| {
        a.drop_look(None, POINT::default(), &[]);
        a.hurry = 12; // look at the folders more often for a while
        a.poll_folders();
    });
}

/// Start dragging an item out of a fence. Runs until the mouse button is released.
pub(super) fn start(h: HWND, path: &str) {
    let Some(data) = shell::data_object(path) else { return };
    unsafe {
        let _ = ReleaseCapture();
    }
    #[cfg(debug_assertions)]
    if FAKE.load(Relaxed) != -1 {
        // The real drag loop follows the real mouse, which tests must not use.
        SIM.with(|s| *s.borrow_mut() = Some((data, None)));
        return;
    }
    let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    if let Err(e) = unsafe { SHDoDragDrop(Some(h), &data, None, all) } {
        eprintln!("drag: {e}");
    }
    leave();
    with(|a| a.hurry = 12);
}

/// Feeds a pretend drag through the same code as a real one. True while one is going on.
#[cfg(debug_assertions)]
pub(super) fn simulate(done: bool) -> bool {
    let Some((data, was)) = SIM.with(|s| s.borrow_mut().take()) else { return false };
    let p = cursor();
    let now = with(|a| a.fence_at(p, 0)).flatten();
    let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    match now {
        Some(id) if now != was => enter(id, &data, MK_LBUTTON, p, &mut effect),
        Some(id) => over(id, MK_LBUTTON, p, &mut effect),
        None => leave(),
    }
    if !done {
        SIM.with(|s| *s.borrow_mut() = Some((data, now)));
    } else if let Some(id) = now {
        let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        release(id, &data, MODIFIERKEYS_FLAGS(0), p, &mut effect);
    }
    true
}

fn parent(p: &str) -> Option<String> {
    Some(std::path::Path::new(p).parent()?.to_string_lossy().trim_end_matches('\\').to_lowercase())
}

impl App {
    pub(super) fn drop_to(&mut self, id: u32, p: POINT, paths: &[String]) -> To {
        let hit = self.hit(id, p);
        let Some(t) = self.st.fences.iter().find(|f| f.id == id).map(|f| f.tab()) else { return To::Nothing };
        if t.plugin.is_some() {
            return To::Nothing;
        }
        let Some(folder) = t.dir() else {
            if !paths.is_empty() && paths.iter().all(|p| self.items.contains_key(p)) {
                return To::Keep;
            }
            return shell::desktop_dir().map_or(To::Nothing, To::Dir);
        };
        // The Recycle Bin and the like are not files.
        if paths.iter().any(|p| p.starts_with("::")) {
            return To::Nothing;
        }
        let sub = match hit {
            Some(Hit::Item(i)) => t.items.get(i).filter(|i| !paths.contains(i)).and_then(|i| match i.strip_suffix(UP) {
                // On the ".." row: into the folder above.
                Some(d) => std::path::Path::new(d).parent().map(|p| p.to_string_lossy().into_owned()),
                None => self.extra.get(i).filter(|e| e.ext == "folder").map(|_| i.clone()),
            }),
            _ => None,
        };
        let dir = sub.unwrap_or_else(|| folder.to_string());
        let here = Some(dir.trim_end_matches('\\').to_lowercase());
        if !paths.is_empty() && paths.iter().all(|p| parent(p) == here) {
            return To::Nothing; // already in this folder
        }
        To::Dir(dir)
    }
    /// Highlight the fence under the drag, and the subfolder if that is where it would land.
    fn drop_look(&mut self, id: Option<u32>, p: POINT, paths: &[String]) -> To {
        let to = id.map_or(To::Nothing, |id| self.drop_to(id, p, paths));
        let hit = id.and_then(|id| self.hit(id, p));
        let mut paint = vec![];
        for k in 0..self.wins.len() {
            let here = Some(self.wins[k].id) == id;
            let f = self.st.fences.iter().find(|f| f.id == self.wins[k].id);
            let folder = f.and_then(|f| f.tab().dir().map(String::from));
            let sub = match (&to, &folder, hit) {
                (To::Dir(d), Some(f), Some(Hit::Item(i))) if here && d != f => Some(i),
                _ => None,
            };
            let rolled = f.is_some_and(|f| f.rolled);
            let l = &mut self.wins[k].look;
            let new = (here && to != To::Nothing, here && rolled, sub);
            // Leave the normal pointing highlight alone on fences this drag never touched.
            if (l.over, l.peek && rolled, l.hot) != new && (here || l.over) {
                (l.over, l.peek, l.hot) = new;
                paint.push(self.wins[k].id);
            }
        }
        paint.into_iter().for_each(|i| self.paint(i));
        to
    }
    /// Holding a drag over a tab opens that tab.
    fn drop_tab(&mut self, id: u32, p: POINT, since: &mut Option<(usize, Instant)>) {
        let Some(Hit::Tab(i)) = self.hit(id, p) else {
            *since = None;
            return;
        };
        match since {
            Some((k, t)) if *k == i => {
                if t.elapsed() > Duration::from_millis(500) {
                    if let Some(f) = self.st.fence(id).filter(|f| f.cur != i) {
                        f.cur = i;
                        self.paint(id);
                    }
                }
            }
            _ => *since = Some((i, Instant::now())),
        }
    }
    fn place_at(&mut self, id: u32, p: POINT) -> Option<(usize, usize)> {
        let w = self.wins.iter().find(|w| w.id == id)?;
        let f = self.st.fences.iter().find(|f| f.id == id)?;
        let m = self.metrics(w.scale);
        let l = view::layout(f, w.r.2, w.r.3, w.look.scroll, m, &mut self.fonts);
        Some((f.cur, l.insert_at(p.x - w.r.0, p.y - w.r.1, f.tab().list)))
    }
    fn keep(&mut self, id: u32, p: POINT, paths: &[String]) {
        let Some((_, at)) = self.place_at(id, p) else { return };
        for (k, path) in paths.iter().enumerate() {
            self.st.move_item(path, id, at + k);
        }
        self.save();
        self.paint_all();
    }
    /// Remember where files were dropped: they appear on the desktop a moment later.
    fn expect(&mut self, id: u32, p: POINT, paths: &[String]) {
        if self.st.fence(id).is_none_or(|f| !f.tab().plain()) {
            return;
        }
        let Some((tab, at)) = self.place_at(id, p) else { return };
        let names = paths.iter().filter_map(|p| Some(std::path::Path::new(p).file_name()?.to_string_lossy().to_lowercase())).collect();
        self.expected = Some(Expect { names, id, tab, at, until: Instant::now() + Duration::from_secs(600) });
    }
    /// Put new desktop items where they were dropped, before the rules see them.
    pub(super) fn settle(&mut self, items: &[Item]) -> bool {
        let Some(e) = self.expected.take().filter(|e| e.until > Instant::now()) else { return false };
        let mut placed = false;
        for i in items {
            let name = std::path::Path::new(&i.path).file_name().map(|n| n.to_string_lossy().to_lowercase());
            if name.is_some_and(|n| e.names.contains(&n)) {
                placed |= self.st.adopt(&i.path, e.id, e.tab, e.at);
            }
        }
        self.expected = Some(e);
        placed
    }
}

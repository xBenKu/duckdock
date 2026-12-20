//! Looks for updates on its own thread and shows the result as a small fence.
use super::*;
use crate::plugins::Row;
use crate::updater::{self, Release, VERSION};

/// What the app asks for.
pub struct Ask {
    /// Download as well, so it is ready for the next start.
    pub download: bool,
    /// Asked for in Settings: also tell when there is nothing new.
    pub manual: bool,
    pub skip: String,
    /// Programs of plugins that can be updated.
    pub plugins: Vec<PathBuf>,
}
pub enum Found {
    Nothing { manual: bool },
    Available(Release),
    Ready(Release),
    Failed { why: String, manual: bool },
}
const NOTE: &str = "@update";
const WIDTH: i32 = 380;

/// `exe` is replaced on the next start, plugins the next time they start.
pub fn start(exe: PathBuf) -> (Sender<Ask>, Receiver<Found>) {
    let (ask, asks) = channel::<Ask>();
    let (tell, found) = channel();
    std::thread::spawn(move || {
        for a in asks {
            let result = match updater::latest() {
                Err(why) => Found::Failed { why, manual: a.manual },
                Ok(r) if !updater::newer(&r.version, VERSION) || (!a.manual && r.version == a.skip) => Found::Nothing { manual: a.manual },
                Ok(r) if !a.download => Found::Available(r),
                Ok(r) => {
                    let mut got = r.exe.as_ref().map(|x| updater::download(x, &exe)).unwrap_or(Err("the release has no duckdock.exe".into()));
                    for p in &a.plugins {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                        if got.is_ok()
                            && let Some((_, asset)) = r.plugins.iter().find(|x| x.0 == name)
                        {
                            got = updater::download(asset, p);
                        }
                    }
                    match got {
                        Ok(_) => Found::Ready(r),
                        Err(why) => Found::Failed { why, manual: a.manual },
                    }
                }
            };
            let _ = tell.send(result);
            let _ = unsafe { PostMessageW(Some(HWND(MAIN.load(Relaxed) as *mut _)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
        }
    });
    (ask, found)
}

fn row(text: &str, color: &str, id: Option<&str>) -> Row {
    Row { text: text.into(), color: color.into(), id: id.map(String::from), ..Default::default() }
}
fn head(text: &str, right: &str) -> Row {
    Row { text: text.into(), color: "muted".into(), fill: "-".into(), right: right.into(), right_color: "accent".into(), ..Default::default() }
}

impl App {
    fn plugin_programs(&self) -> Vec<PathBuf> {
        self.plugins.iter().filter_map(|m| m.own_program()).collect()
    }
    pub(super) fn check_updates(&mut self, manual: bool) {
        if !manual && !self.st.auto_update && self.update_status.starts_with("Update") {
            return; // already told once
        }
        self.update_status = "Checking…".into();
        let ask = Ask { download: self.st.auto_update, manual, skip: self.st.skip_version.clone(), plugins: self.plugin_programs() };
        let _ = self.updates.send(ask);
        self.panel_paint();
    }
    pub(super) fn update_news(&mut self) {
        while let Ok(f) = self.found.try_recv() {
            match f {
                Found::Nothing { manual } => {
                    self.update_status = "Up to date.".into();
                    if manual {
                        self.note(vec![head("// UP TO DATE", VERSION), row("This is the newest version.", "", None), row("> ok", "accent", Some("close"))]);
                    }
                }
                Found::Failed { why, manual } => {
                    self.update_status = format!("Check failed: {why}");
                    if manual {
                        self.note(vec![head("// UPDATE", "FAILED"), row(&why, "warn", None), row("> ok", "accent", Some("close"))]);
                    }
                }
                Found::Available(r) => {
                    self.update_status = format!("Update {} available.", r.version);
                    let mut rows = vec![head("// UPDATE AVAILABLE", &format!("v{}", r.version))];
                    rows.extend(r.notes.iter().map(|n| row(&format!("+ {n}"), "", None)));
                    rows.extend([row("> install, ready on the next start", "accent", Some("install")), row("> not this version", "muted", Some("skip"))]);
                    self.pending = Some(r.version.clone());
                    self.note(rows);
                }
                Found::Ready(r) => {
                    self.update_status = format!("Update {} ready.", r.version);
                    self.st.notes = r.notes.clone();
                    self.save();
                    let mut rows = vec![head("// UPDATE READY", &format!("v{}", r.version))];
                    rows.extend(r.notes.iter().map(|n| row(&format!("+ {n}"), "", None)));
                    rows.extend([row("> restart now", "accent", Some("restart")), row("> later, on the next start", "muted", Some("close"))]);
                    self.note(rows);
                }
            }
        }
        self.panel_paint();
    }
    /// After an update: say once what changed.
    pub(super) fn after_update(&mut self) {
        let was = std::mem::replace(&mut self.st.seen_version, VERSION.into());
        if !was.is_empty() && updater::newer(VERSION, &was) {
            let mut rows = vec![head("// UPDATED", &format!("v{VERSION}"))];
            rows.extend(self.st.notes.iter().map(|n| row(&format!("+ {n}"), "", None)));
            rows.push(row("> ok", "accent", Some("close")));
            self.note(rows);
        }
        self.save();
    }
    /// Shows a note, replacing an older one. Notes are fences that are never saved.
    fn note(&mut self, rows: Vec<Row>) {
        self.st.fences.retain(|f| !f.note);
        let Some(s) = self.screens.iter().find(|s| s.primary).or(self.screens.first()).copied() else { return };
        let (w, h) = (view::px(WIDTH as f32, s.scale), view::px(52. + 22. * rows.len() as f32, s.scale));
        let (x, y) = (s.work.0 + s.work.2 - w - view::px(12., s.scale), s.work.1 + view::px(12., s.scale));
        let id = self.st.next_id();
        let tab = Tab { plugin: Some(NOTE.into()), rows, ..Tab::new("update") };
        self.st.fences.push(Fence { id, x, y, w, h, note: true, tabs: vec![tab], ..Default::default() });
        self.sync();
        if let Some(k) = self.wins.iter().position(|w| w.id == id) {
            let w = self.wins.remove(k);
            unsafe {
                let _ = SetWindowPos(w.hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            self.wins.push(w);
        }
    }
    pub(super) fn note_click(&mut self, id: u32, what: &str) {
        match what {
            "install" => {
                let _ = self.updates.send(Ask { download: true, manual: true, skip: String::new(), plugins: self.plugin_programs() });
                if let Some(t) = self.st.fence(id).map(|f| f.tab_mut()) {
                    t.rows.truncate(1);
                    t.rows.push(row("Downloading…", "muted", None));
                }
                return self.paint(id);
            }
            "skip" => {
                self.st.skip_version = self.pending.take().unwrap_or_default();
                self.save();
            }
            "restart" => return self.restart(),
            _ => {}
        }
        self.st.fences.retain(|f| f.id != id);
        self.sync();
    }
    /// Starts the new version, which waits until this one has ended.
    fn restart(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        if std::process::Command::new(exe).args(["--after", &std::process::id().to_string()]).spawn().is_ok() {
            unsafe {
                let _ = PostMessageW(Some(self.main), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

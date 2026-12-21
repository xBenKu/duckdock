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
        self.update_step = Step::Busy;
        let ask = Ask { download: self.st.auto_update, manual, skip: self.st.skip_version.clone(), plugins: self.plugin_programs() };
        let _ = self.updates.send(ask);
        self.panel_paint();
    }
    pub(super) fn update_news(&mut self) {
        while let Ok(f) = self.found.try_recv() {
            self.update_step = match &f {
                Found::Available(_) => Step::Install,
                Found::Ready(_) => Step::Restart,
                _ => Step::Check,
            };
            let restart = std::mem::take(&mut self.restart_when_ready);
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
                    if restart {
                        return self.restart();
                    }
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
        self.show_note(rows, false);
    }
    fn show_note(&mut self, rows: Vec<Row>, welcome: bool) {
        self.st.fences.retain(|f| !f.note);
        // Where the fences really are; the note that was just dropped does not count.
        let taken: Vec<_> = self.wins.iter().filter(|w| self.st.fences.iter().any(|f| f.id == w.id)).map(|w| w.r).collect();
        let mut screens: Vec<Screen> = self.screens.clone();
        screens.sort_by_key(|s| !s.primary);
        // The first screen with room, otherwise the one where it covers the least.
        let spots = screens.iter().map(|s| {
            let size = (view::px(WIDTH as f32, s.scale), view::px(52. + 22. * rows.len() as f32, s.scale));
            (free_spot(&taken, s.work, size, view::px(12., s.scale)), size)
        });
        let Some(((x, y, _), (w, h))) = spots.min_by_key(|(spot, _)| spot.2) else { return };
        let id = self.st.next_id();
        let name = if welcome { "welcome" } else { "update" };
        let tab = Tab { plugin: Some(NOTE.into()), rows, ..Tab::new(name) };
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
                self.fetch();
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
            // The window cannot be made while the app is in use here.
            "settings" => unsafe {
                let _ = PostMessageW(Some(self.main), WM_SETTINGS, WPARAM(0), LPARAM(0));
            },
            "stay" => shell::set_autostart(false),
            _ => {}
        }
        self.st.fences.retain(|f| f.id != id);
        self.sync();
    }
    fn fetch(&mut self) {
        self.update_step = Step::Busy;
        self.update_status = "Downloading…".into();
        let _ = self.updates.send(Ask { download: true, manual: true, skip: String::new(), plugins: self.plugin_programs() });
        self.panel_paint();
    }
    /// The button in Settings: download if needed, then restart into the new version.
    pub(super) fn install_update(&mut self) {
        match self.update_step {
            Step::Restart => self.restart(),
            Step::Install => {
                self.restart_when_ready = true;
                self.fetch();
            }
            _ => {}
        }
    }
    /// The first start: where the settings are, and that it starts with Windows.
    pub(super) fn welcome(&mut self) {
        let auto = shell::autostart();
        let mut rows = vec![head("// WELCOME", &format!("v{VERSION}")), row("Settings: click the duck next to the clock.", "", None)];
        if auto {
            rows.push(row("DUCKDOCK now starts with Windows.", "", None));
        }
        rows.push(row("> open settings", "accent", Some("settings")));
        if auto {
            rows.push(row("> don't start with Windows", "muted", Some("stay")));
        }
        rows.push(row("> ok", "accent", Some("close")));
        self.show_note(rows, true);
    }
    /// Starts the new version, which waits until this one has ended.
    pub(super) fn restart(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        if std::process::Command::new(exe).args(["--after", &std::process::id().to_string()]).spawn().is_ok() {
            unsafe {
                let _ = PostMessageW(Some(self.main), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

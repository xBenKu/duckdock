//! Plugins are separate programs. They print rows as JSON lines and read clicks the same way,
//! so a broken plugin cannot take the desktop down with it. See plugins/README.md.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;

const MAX_ROWS: usize = 200;
const MAX_LINE: u64 = 1 << 20;

/// One line in a plugin's fence.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Row {
    pub text: String,
    /// Shown at the right edge.
    pub right: String,
    /// "", "accent", "muted" or "warn".
    pub color: String,
    /// The same for `right`, which is otherwise small and muted.
    pub right_color: String,
    /// 0 to 1 draws a bar under the text.
    pub bar: Option<f32>,
    /// 0 to 1 draws `[####....]` between the text and `right`. Bars in a fence line up.
    pub meter: Option<f32>,
    /// Repeated to fill the space between the text and `right`, such as "." or "-".
    pub fill: String,
    /// Large digits, such as a clock. They grow with the fence.
    pub big: bool,
    /// What large digits are made of: "" for `#`, "self", "solid" or "dots".
    pub digits: String,
    /// Less space between lines, for pictures made of characters.
    pub tight: bool,
    /// Makes the row a text box. The value is the hint shown while it is empty.
    pub input: Option<String>,
    /// A file or folder: the row gets its icon, opens, can be dragged out and has the Windows menu.
    /// A folder ends with a backslash.
    pub path: Option<String>,
    /// Sent back when the row is clicked.
    pub id: Option<String>,
}
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Program and arguments, started inside the plugin's folder.
    pub run: Vec<String>,
    /// What it roughly costs, shown while it is off. Running plugins are measured.
    #[serde(default)]
    pub cost: String,
    /// First size of its fence: width and height at 100% scaling.
    #[serde(default)]
    pub size: Option<(u16, u16)>,
    #[serde(skip)]
    pub id: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

/// Every folder inside these with a valid plugin.json, plus what was wrong with the others.
/// The first folder wins when two hold a plugin of the same name: the ones that come with
/// DUCKDOCK sit next to it and go first, so a plugin left over from an older version is ignored.
pub fn discover(dirs: &[PathBuf]) -> (Vec<Manifest>, Vec<String>) {
    let (mut good, mut bad): (Vec<Manifest>, Vec<String>) = (vec![], vec![]);
    for dir in dirs {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let (dir, id) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if good.iter().any(|m| m.id == id) {
                continue;
            }
            let Ok(text) = fs::read_to_string(dir.join("plugin.json")) else { continue };
            match serde_json::from_str::<Manifest>(text.trim_start_matches('\u{feff}')) {
                Ok(m) if !m.run.is_empty() => good.push(Manifest { id, dir, ..m }),
                Ok(_) => bad.push(format!("{id}: \"run\" is empty")),
                Err(e) => bad.push(format!("{id}: {e}")),
            }
        }
    }
    good.sort_by_key(|m| m.name.to_lowercase());
    (good, bad)
}
impl Manifest {
    /// The program, if it is a file of the plugin itself: those can be updated.
    pub fn own_program(&self) -> Option<PathBuf> {
        let p = self.dir.join(&self.run[0]);
        (p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).then_some(p)
    }
}

pub enum News {
    Rows(Vec<Row>),
    Ended,
}
/// How much a program uses: percent of the whole processor, averaged over half a minute, and memory.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Usage {
    pub cpu: f32,
    pub mb: f32,
}
impl Usage {
    pub fn word(self) -> &'static str {
        if self.cpu >= 3. || self.mb >= 300. {
            "heavy"
        } else if self.cpu >= 0.5 || self.mb >= 60. {
            "medium"
        } else {
            "light"
        }
    }
}
/// How many programs can run at the same moment: Task Manager counts its percentages of all of them.
fn threads() -> f32 {
    std::thread::available_parallelism().map_or(1., |n| n.get() as f32)
}
#[derive(Default)]
struct Meter {
    /// Clock of the processor, and how much of it the program used.
    samples: VecDeque<(u64, u64)>,
}
impl Meter {
    fn sample(&mut self, process: HANDLE) {
        let mut used = 0;
        // Counted in cycles: ordinary process times are too coarse for programs this small.
        if unsafe { QueryProcessCycleTime(process, &mut used) }.is_ok() {
            self.samples.push_back((unsafe { std::arch::x86_64::_rdtsc() }, used));
            if self.samples.len() > 20 {
                self.samples.pop_front();
            }
        }
    }
    fn usage(&self, process: HANDLE) -> Option<Usage> {
        let (a, b) = (self.samples.front()?, self.samples.back()?);
        if a.0 == b.0 {
            return None;
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&m) as u32;
        unsafe { GetProcessMemoryInfo(process, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size) }.ok()?;
        Some(Usage { cpu: (b.1 - a.1) as f32 / (b.0 - a.0) as f32 * 100. / threads(), mb: m.PrivateUsage as f32 / 1048576. })
    }
}
struct Running {
    meter: Meter,
    child: Child,
    clicks: Sender<String>,
    serial: u32,
}
pub struct Host {
    own: Meter,
    running: HashMap<String, Running>,
    serial: u32,
    job: Option<HANDLE>,
    logs: PathBuf,
    news: Sender<(String, u32, News)>,
    wake: fn(),
}
#[derive(Deserialize)]
struct Message {
    rows: Vec<Row>,
}

impl Host {
    pub fn new(logs: PathBuf, news: Sender<(String, u32, News)>, wake: fn()) -> Self {
        // Windows ends everything in the job when DUCKDOCK goes away, even after a crash.
        let job = unsafe {
            CreateJobObjectW(None, None).ok().filter(|j| {
                let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                // Programs that a plugin opens for the user are not in the job and stay open.
                i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
                SetInformationJobObject(*j, JobObjectExtendedLimitInformation, &i as *const _ as *const _, size_of_val(&i) as u32).is_ok()
            })
        };
        Self { own: Meter::default(), running: HashMap::new(), serial: 0, job, logs, news, wake }
    }
    pub fn is_running(&self, id: &str) -> bool {
        self.running.contains_key(id)
    }
    /// Call this every second or two.
    pub fn sample(&mut self) {
        self.own.sample(unsafe { GetCurrentProcess() });
        for r in self.running.values_mut() {
            r.meter.sample(HANDLE(r.child.as_raw_handle()));
        }
    }
    pub fn usage(&self, id: &str) -> Option<Usage> {
        let r = self.running.get(id)?;
        r.meter.usage(HANDLE(r.child.as_raw_handle()))
    }
    /// DUCKDOCK without its plugins.
    pub fn own_usage(&self) -> Option<Usage> {
        self.own.usage(unsafe { GetCurrentProcess() })
    }
    /// False for messages from a copy that was already stopped.
    pub fn is_current(&self, id: &str, serial: u32) -> bool {
        self.running.get(id).is_some_and(|r| r.serial == serial)
    }
    pub fn start(&mut self, m: &Manifest) -> std::io::Result<()> {
        self.stop(&m.id);
        fs::create_dir_all(&self.logs)?;
        let log = fs::File::create(self.logs.join(format!("{}.log", m.id)))?;
        let local = m.dir.join(&m.run[0]);
        // An update downloaded for it takes its place now, while it is not running.
        if let Err(e) = crate::updater::swap(&local) {
            eprintln!("could not update {}: {e}", m.id);
        }
        let program = if local.is_file() { local } else { PathBuf::from(&m.run[0]) };
        let mut child = Command::new(program)
            .args(&m.run[1..])
            .current_dir(&m.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .creation_flags(0x0800_0000) // no console window
            .spawn()?;
        if let Some(j) = self.job {
            unsafe {
                let _ = AssignProcessToJobObject(j, HANDLE(child.as_raw_handle()));
            }
        }
        self.serial += 1;
        let (serial, id) = (self.serial, m.id.clone());
        let (out, mut input) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        let (clicks, queue) = channel::<String>();
        // Writing has its own thread: a plugin that never reads must not block the app.
        std::thread::spawn(move || {
            for line in queue {
                if writeln!(input, "{line}").and_then(|_| input.flush()).is_err() {
                    break;
                }
            }
        });
        let (news, wake) = (self.news.clone(), self.wake);
        std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            let mut line = vec![];
            loop {
                line.clear();
                match r.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
                    Ok(n) if n > 0 => {}
                    _ => break,
                }
                // Anything that is not a message is ignored, such as stray prints.
                if let Ok(mut m) = serde_json::from_slice::<Message>(&line) {
                    m.rows.truncate(MAX_ROWS);
                    let _ = news.send((id.clone(), serial, News::Rows(m.rows)));
                    wake();
                }
            }
            let _ = news.send((id, serial, News::Ended));
            wake();
        });
        self.running.insert(m.id.clone(), Running { meter: Meter::default(), child, clicks, serial });
        Ok(())
    }
    pub fn stop(&mut self, id: &str) {
        if let Some(mut r) = self.running.remove(id) {
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }
    pub fn click(&self, id: &str, row: &str) {
        self.send(id, serde_json::json!({"event": "click", "id": row}));
    }
    pub fn input(&self, id: &str, text: &str) {
        self.send(id, serde_json::json!({"event": "input", "text": text}));
    }
    fn send(&self, id: &str, message: serde_json::Value) {
        if let Some(r) = self.running.get(id) {
            let _ = r.clicks.send(message.to_string());
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        for id in self.running.keys().cloned().collect::<Vec<_>>() {
            self.stop(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::Duration;
    fn plugin(dir: &Path, id: &str, json: &str) {
        fs::create_dir_all(dir.join(id)).unwrap();
        fs::write(dir.join(id).join("plugin.json"), json).unwrap();
    }
    #[test]
    fn measures_a_busy_program() {
        let mut m = Meter::default();
        let me = unsafe { GetCurrentProcess() };
        assert!(m.usage(me).is_none());
        m.sample(me);
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_millis(300) {}
        m.sample(me);
        let u = m.usage(me).unwrap();
        assert!(u.cpu * threads() > 60. && u.cpu <= 101. && u.mb > 0.5, "{u:?}"); // other tests may run beside it
        assert_eq!(Usage { cpu: 100. / 32., mb: 1. }.word(), "heavy"); // one busy core of 32
        assert_eq!((Usage { cpu: 0.1, mb: 110. }.word(), Usage { cpu: 0.2, mb: 20. }.word()), ("medium", "light"));
    }
    #[test]
    fn plugins_next_to_the_program_come_first() {
        let root = std::env::temp_dir().join(format!("duckdock-places-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        plugin(&a, "clock", r#"{"name":"Clock","run":["clock.exe"]}"#);
        plugin(&b, "clock", r#"{"name":"Old clock","run":["python","main.py"]}"#);
        plugin(&b, "mine", r#"{"name":"Mine","run":["x.exe"]}"#);
        let (good, _) = discover(&[a.clone(), b]);
        assert_eq!(good.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Clock", "Mine"]);
        assert!(good[0].own_program().is_none()); // no clock.exe there yet
        fs::write(a.join("clock").join("clock.exe"), "MZ").unwrap();
        assert_eq!(discover(&[a]).0[0].own_program(), Some(root.join("a").join("clock").join("clock.exe")));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn finds_runs_and_outlives_bad_plugins() {
        let dir = std::env::temp_dir().join(format!("duckdock-plugins-{}", std::process::id()));
        plugin(&dir, "broken", "{ nope");
        plugin(&dir, "echo", r#"{"name":"Echo","run":["cmd","/c","echo hello& echo {\"rows\":[{\"text\":\"hi\",\"bar\":0.5}]}& exit 3"]}"#);
        plugin(&dir, "missing", r#"{"name":"Missing","run":["no-such-program-here"]}"#);
        let (good, bad) = discover(&[dir.clone()]);
        assert_eq!((good.len(), bad.len()), (2, 1));
        let (tx, rx) = channel();
        let mut h = Host::new(dir.join("logs"), tx, || {});
        // cmd needs its quotes untouched, so use a script instead of the inline command.
        fs::write(dir.join("echo").join("run.cmd"), "@echo hello\r\n@echo {\"rows\":[{\"text\":\"hi\",\"bar\":0.5}]}\r\n").unwrap();
        let echo = Manifest { run: vec!["run.cmd".into()], ..good[0].clone() };
        h.start(&echo).unwrap();
        let (id, serial, first) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(id == "echo" && h.is_current("echo", serial));
        assert!(matches!(first, News::Rows(r) if r[0].text == "hi" && r[0].bar == Some(0.5)));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(10)).unwrap().2, News::Ended));
        h.click("echo", "x"); // after the end: ignored
        h.stop("echo");
        assert!(!h.is_current("echo", serial));
        assert!(h.start(&good[1]).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}

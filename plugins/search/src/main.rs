#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Search plugin for DUCKDOCK: finds files by name while you type.
//!
//!   search                     talk to DUCKDOCK over standard input and output
//!   search --bench WORD ...    time some searches
//!
//! It only reads file names. Nothing leaves the computer.
mod index;

use index::{Found, Index, appeared, background, give_back_memory, rest, scan, settle};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

const SHOW: usize = 50;
/// Reading the disks can wait until Windows has finished starting: the saved index answers already.
const WAIT: Duration = Duration::from_secs(180);

struct Shared {
    index: RwLock<Index>,
    /// The text to search for, and a number that grows with every change.
    query: Mutex<String>,
    serial: AtomicUsize,
    changed: Condvar,
    scanning: AtomicBool,
    progress: AtomicU32,
    /// New files seen while a fresh index is being built, to add to it as well.
    recent: Mutex<Vec<PathBuf>>,
    missed: AtomicBool,
}

fn home() -> PathBuf {
    let base = std::env::var_os("DUCKDOCK_SEARCH_HOME").or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("DUCKDOCK").into()));
    PathBuf::from(base.unwrap_or_default())
}
/// All built-in disks, unless DUCKDOCK_SEARCH_ROOTS names other folders.
fn roots() -> Vec<PathBuf> {
    if let Some(r) = std::env::var_os("DUCKDOCK_SEARCH_ROOTS") {
        return std::env::split_paths(&r).collect();
    }
    use windows::{Win32::Storage::FileSystem::GetDriveTypeW, core::HSTRING};
    const FIXED: u32 = 3;
    (b'A'..=b'Z').map(|c| format!("{}:\\", c as char)).filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == FIXED).map(PathBuf::from).collect()
}
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--bench") {
        return bench(&args[1..]);
    }
    let s = Arc::new(Shared {
        index: RwLock::new(Index::default()),
        query: Mutex::default(),
        serial: AtomicUsize::new(1),
        changed: Condvar::new(),
        scanning: AtomicBool::new(true),
        progress: AtomicU32::new(0),
        recent: Mutex::default(),
        missed: AtomicBool::new(false),
    });
    let t = s.clone();
    std::thread::spawn(move || keep_fresh(&t));
    let t = s.clone();
    std::thread::spawn(move || answer(&t));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        if m["event"] == "input" {
            *s.query.lock().unwrap() = m["text"].as_str().unwrap_or_default().to_string();
            s.serial.fetch_add(1, SeqCst); // stops the search for the previous text
            s.changed.notify_all();
        }
    }
    std::process::exit(0); // DUCKDOCK closed the pipe
}

/* ---------- keeping the index up to date ---------- */
fn keep_fresh(s: &Arc<Shared>) {
    background();
    let file = home().join("search-index.bin");
    let roots = roots();
    for r in &roots {
        let (s, r) = (s.clone(), r.clone());
        std::thread::spawn(move || watch(&s, r));
    }
    // Yesterday's index answers at once while the disks are read again.
    let ready = Index::load(&file);
    let had_one = ready.is_some();
    if let Some(x) = ready {
        *s.index.write().unwrap() = x;
    }
    if had_one {
        s.scanning.store(false, SeqCst);
        s.changed.notify_all();
        // Tests cannot wait that long.
        let wait = std::env::var("DUCKDOCK_SEARCH_WAIT").ok().and_then(|w| w.parse().ok()).map_or(WAIT, Duration::from_secs);
        std::thread::sleep(wait);
    }
    let mut first = true;
    loop {
        s.scanning.store(true, SeqCst);
        s.changed.notify_all();
        s.missed.store(false, SeqCst);
        s.progress.store(0, SeqCst);
        s.recent.lock().unwrap().clear();
        if first && !had_one {
            scan(&s.index, &roots, threads(), &s.progress);
        } else {
            let fresh = RwLock::new(Index::default());
            // There is no hurry: the saved index already answers.
            scan(&fresh, &roots, 2, &s.progress);
            for p in std::mem::take(&mut *s.recent.lock().unwrap()) {
                appeared(&fresh, &p);
            }
            *s.index.write().unwrap() = fresh.into_inner().unwrap();
        }
        first = false;
        if let Err(e) = settle(&s.index, &file) {
            eprintln!("could not save {}: {e}", file.display());
            s.index.write().unwrap().shrink();
        }
        give_back_memory();
        s.scanning.store(false, SeqCst);
        s.changed.notify_all();
        // Once a day, or sooner if Windows could not report every change.
        let done = Instant::now();
        while done.elapsed() < Duration::from_secs(if s.missed.load(SeqCst) { 300 } else { 86400 }) {
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}
/// Windows reports new and renamed files as they happen. Deleted ones are noticed when shown.
fn watch(s: &Shared, root: PathBuf) {
    use windows::{Win32::Storage::FileSystem::*, core::HSTRING};
    background();
    unsafe {
        let Ok(dir) = CreateFileW(
            &HSTRING::from(root.as_os_str()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        ) else {
            return eprintln!("cannot watch {}", root.display());
        };
        let mut buf = vec![0u32; 64 * 1024];
        loop {
            let mut n = 0;
            let size = buf.len() as u32 * 4;
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
            if ReadDirectoryChangesW(dir, buf.as_mut_ptr() as *mut _, size, true, what, Some(&mut n), None, None).is_err() {
                s.missed.store(true, SeqCst);
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            if n == 0 {
                s.missed.store(true, SeqCst); // too many at once
                continue;
            }
            let mut at = buf.as_ptr() as *const u8;
            loop {
                let i = &*(at as *const FILE_NOTIFY_INFORMATION);
                if i.Action == FILE_ACTION_ADDED || i.Action == FILE_ACTION_RENAMED_NEW_NAME {
                    let name = std::slice::from_raw_parts(i.FileName.as_ptr(), i.FileNameLength as usize / 2);
                    let path = root.join(String::from_utf16_lossy(name));
                    if s.scanning.load(SeqCst) {
                        s.recent.lock().unwrap().push(path.clone());
                    }
                    appeared(&s.index, &path);
                }
                if i.NextEntryOffset == 0 {
                    break;
                }
                at = at.add(i.NextEntryOffset as usize);
            }
        }
    }
}

/* ---------- answering ---------- */
fn say(rows: Vec<Value>) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", json!({ "rows": rows }));
    let _ = out.flush();
}
fn count(n: usize) -> String {
    let d = n.to_string();
    let parts: Vec<&str> = d.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).unwrap()).collect();
    parts.join(" ")
}
fn show(s: &Shared, found: &[Found], total: usize, took: Option<Duration>) {
    let mut rows = vec![json!({"input": "Find a file…"})];
    for f in found {
        let path = f.path() + if f.dir { "\\" } else { "" };
        rows.push(json!({"text": f.name, "right": f.parent, "path": path}));
    }
    let index = if s.scanning.load(SeqCst) {
        json!({"text": "// READING DISKS", "fill": ".", "color": "muted", "right": count(s.progress.load(SeqCst) as usize), "right_color": "accent"})
    } else {
        json!({"text": "// INDEX", "fill": "-", "color": "muted", "right": format!("{} FILES", count(s.index.read().unwrap().len())), "right_color": "accent"})
    };
    if let Some(t) = took {
        rows.push(json!({"text": format!("// {} FOUND", count(total)), "fill": "-", "color": "muted", "right": format!("{:.1} ms", t.as_secs_f64() * 1000.), "right_color": "accent"}));
        if s.scanning.load(SeqCst) {
            rows.push(index);
        }
    } else {
        rows.push(index);
    }
    say(rows);
}
/// Best matches for a text, each file once.
fn find(s: &Shared, q: &str, mine: usize) -> Option<(Vec<Found>, usize, Duration)> {
    let t = Instant::now();
    let (mut found, total) = s.index.read().unwrap().search(q, SHOW * 2, &s.serial, mine)?;
    let took = t.elapsed();
    let mut seen = std::collections::HashSet::new();
    found.retain(|f| seen.insert(f.path().to_lowercase()));
    Some((found, total, took))
}
fn answer(s: &Shared) {
    let mut done = 0;
    let mut used = false;
    loop {
        let mut q = s.query.lock().unwrap();
        while s.serial.load(SeqCst) == done {
            let wait = if s.scanning.load(SeqCst) { 1 } else if used { 30 } else { 3600 };
            let (next, timeout) = s.changed.wait_timeout(q, Duration::from_secs(wait)).unwrap();
            q = next;
            if timeout.timed_out() && std::mem::take(&mut used) {
                rest(); // nobody has searched for a while
            }
            if timeout.timed_out() && s.scanning.load(SeqCst) {
                break; // show progress, and more results as they come in
            }
            if !timeout.timed_out() {
                break;
            }
        }
        let (text, mine) = (q.clone(), s.serial.load(SeqCst));
        drop(q);
        done = mine;
        if text.trim().is_empty() {
            show(s, &[], 0, None);
            continue;
        }
        used = true;
        let Some((mut found, total, took)) = find(s, &text, mine) else { continue };
        show(s, &found[..found.len().min(SHOW)], total, Some(took));
        // Now that the answer is on screen, drop files that no longer exist.
        let before = found.len().min(SHOW);
        let mut gone = 0;
        let mut kept = 0;
        found.retain(|f| {
            if kept >= SHOW || s.serial.load(SeqCst) != mine {
                return true;
            }
            let there = std::fs::symlink_metadata(f.path()).is_ok();
            kept += there as usize;
            gone += !there as usize;
            there
        });
        if gone > 0 && before > 0 && s.serial.load(SeqCst) == mine {
            show(s, &found[..found.len().min(SHOW)], total.saturating_sub(gone), Some(took));
        }
    }
}

/* ---------- timing ---------- */
fn bench(words: &[String]) {
    let file = home().join("search-index.bin");
    let t = Instant::now();
    let x = Index::load(&file).unwrap_or_else(|| {
        let x = RwLock::new(Index::default());
        scan(&x, &roots(), threads(), &AtomicU32::new(0));
        x.into_inner().unwrap()
    });
    let mut out = format!("{} files ready in {:.2} s, {} MB in memory\n", count(x.len()), t.elapsed().as_secs_f32(), x.bytes() >> 20);
    if !file.exists() {
        let _ = x.save(&file);
    }
    let go = AtomicUsize::new(1);
    for w in words {
        let mut times: Vec<f64> = vec![];
        let mut last = None;
        for _ in 0..15 {
            let t = Instant::now();
            last = x.search(w, SHOW * 2, &go, 1);
            times.push(t.elapsed().as_secs_f64() * 1000.);
        }
        times.sort_by(f64::total_cmp);
        let (f, n) = last.unwrap();
        out += &format!("{w:?}: median {:.1} ms, slowest {:.1} ms, {} found, first: {:?}\n", times[7], times[14], count(n), f.first().map(Found::path));
    }
    // The release build has no console, so the result also goes to a file.
    let _ = std::fs::write(home().join("bench.txt"), &out);
    print!("{out}");
}

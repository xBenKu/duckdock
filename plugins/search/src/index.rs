//! Every file name on the disks, kept in memory and searched in parallel.
use memchr::memmem;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, RwLock};

pub const NONE: u32 = u32::MAX;
/// Folders that only hold copies or rubbish.
const SKIP: [&str; 4] = ["$recycle.bin", "system volume information", "winsxs", "$windows.~bt"];
/// Folders whose contents people rarely look for: found, but listed last.
const DULL: [&str; 16] = [
    "windows", "programdata", "appdata", "node_modules", ".git", "__pycache__", "cache", "caches", "temp", "tmp", ".cargo", ".rustup", "site-packages",
    "packages", "installer", "target",
];
const NICE: [&str; 6] = ["start menu", "desktop", "documents", "downloads", "pictures", "music"];

#[derive(Clone, Copy)]
struct Entry {
    parent: u32,
    /// Where the name starts in `low`. It ends at the next line break.
    low: u32,
    /// Where the original spelling starts in `names`, or NONE if it is the same.
    name: u32,
    weight: i8,
    dir: bool,
}
#[derive(Default)]
pub struct Index {
    entries: Vec<Entry>,
    /// Simplified names, one per line.
    low: Vec<u8>,
    names: Vec<u8>,
    /// Folders by a hash of their path, to place new files.
    dirs: HashMap<u64, u32>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub name: String,
    pub parent: String,
    pub dir: bool,
    score: i32,
}
impl Found {
    pub fn path(&self) -> String {
        format!("{}\\{}", self.parent.trim_end_matches('\\'), self.name)
    }
}

/// Lists normally double when full. With millions of names that would waste as much as they hold.
fn room<T>(v: &mut Vec<T>, more: usize) {
    if v.capacity() - v.len() < more {
        v.reserve_exact(more.max(v.len() / 16).max(1024));
    }
}
/// Lower case without accents, so "zolw" also finds "Żółw".
pub fn simple(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ć' | 'ç' | 'č' => 'c',
            'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' | 'ň' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ś' | 'š' => 's',
            'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
            'ý' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            '\n' | '\r' => ' ',
            c => c,
        })
        .collect()
}
/// FNV-1a over a path, one part at a time.
fn hash(parent: u64, low: &[u8]) -> u64 {
    [b"\\", low].concat().iter().fold(parent, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3))
}
const SEED: u64 = 0xcbf2_9ce4_8422_2325;

impl Index {
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn bytes(&self) -> usize {
        self.entries.capacity() * size_of::<Entry>() + self.low.capacity() + self.names.capacity() + self.dirs.capacity() * 17
    }
    /// Gives back memory that was only needed while growing.
    pub fn shrink(&mut self) {
        self.entries.shrink_to_fit();
        self.low.shrink_to_fit();
        self.names.shrink_to_fit();
        self.dirs.shrink_to_fit();
    }
    fn low_of(&self, i: usize) -> &[u8] {
        let a = self.entries[i].low as usize;
        let b = self.entries.get(i + 1).map_or(self.low.len(), |e| e.low as usize);
        &self.low[a..b - 1]
    }
    fn name_of(&self, i: usize) -> &[u8] {
        match self.entries[i].name {
            NONE => self.low_of(i),
            a => {
                let s = &self.names[a as usize..];
                &s[..memchr::memchr(b'\n', s).unwrap_or(s.len())]
            }
        }
    }
    fn path_of(&self, mut i: usize) -> String {
        let mut parts = vec![];
        loop {
            parts.push(String::from_utf8_lossy(self.name_of(i)).into_owned());
            match self.entries[i].parent {
                NONE => break,
                p => i = p as usize,
            }
        }
        parts.reverse();
        let p = parts.join("\\");
        if p.ends_with(':') { p + "\\" } else { p }
    }
    /// Adds one name. `None` when it belongs to a skipped folder or the index is full.
    fn add(&mut self, parent: u32, parent_hash: u64, name: &str, low: &str, dir: bool) -> Option<(u32, u64)> {
        if (dir && SKIP.contains(&low)) || self.low.len() + low.len() + 1 >= NONE as usize || self.entries.len() + 1 >= NONE as usize {
            return None;
        }
        room(&mut self.entries, 1);
        room(&mut self.low, low.len() + 1);
        room(&mut self.names, name.len() + 1);
        let i = self.entries.len() as u32;
        let base = if parent == NONE { 0 } else { self.entries[parent as usize].weight as i32 };
        let ext = low.rsplit_once('.').map_or("", |x| x.1);
        let own = match (dir, low) {
            (true, l) if DULL.contains(&l) => -40,
            (true, l) if NICE.contains(&l) => 25,
            (false, _) if ext == "lnk" => 20,
            (false, _) if ["tmp", "log", "dll", "pdb", "mui", "cat", "manifest", "pyc"].contains(&ext) => -15,
            _ => 0,
        };
        let name_at = if name == low {
            NONE
        } else {
            let a = self.names.len() as u32;
            self.names.extend(name.bytes().map(|b| if b == b'\n' { b' ' } else { b }));
            self.names.push(b'\n');
            a
        };
        // What a file adds is for itself only; a folder passes it on.
        self.entries.push(Entry { parent, low: self.low.len() as u32, name: name_at, weight: (base + own).clamp(-60, 50) as i8, dir });
        self.low.extend_from_slice(low.as_bytes());
        self.low.push(b'\n');
        let h = hash(parent_hash, low.as_bytes());
        if dir {
            self.dirs.insert(h, i);
        }
        Some((i, h))
    }

    /// The best matches. Every word must appear in the name or, with a lower score, in the path.
    /// `current` changes when a newer search makes this one pointless.
    pub fn search(&self, query: &str, keep: usize, current: &AtomicUsize, mine: usize) -> Option<(Vec<Found>, usize)> {
        let q = simple(query);
        let mut words: Vec<&str> = q.split_whitespace().take(8).collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        words.dedup();
        if words.is_empty() || self.entries.is_empty() {
            return Some((vec![], 0));
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12);
        let step = self.entries.len().div_ceil(threads);
        let total = AtomicUsize::new(0);
        let parts: Vec<Option<Vec<(i32, u32)>>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..self.entries.len())
                .step_by(step)
                .map(|from| {
                    let (words, total) = (&words, &total);
                    s.spawn(move || self.search_part(from, (from + step).min(self.entries.len()), words, keep, total, current, mine))
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or(None)).collect()
        });
        let mut best: Vec<(i32, u32)> = parts.into_iter().collect::<Option<Vec<_>>>()?.concat();
        best.sort_unstable_by_key(|(s, i)| (std::cmp::Reverse(*s), *i));
        best.truncate(keep);
        let found = best
            .into_iter()
            .map(|(score, i)| {
                let e = self.entries[i as usize];
                let parent = if e.parent == NONE { String::new() } else { self.path_of(e.parent as usize) };
                Found { name: String::from_utf8_lossy(self.name_of(i as usize)).into_owned(), parent, dir: e.dir, score }
            })
            .collect();
        Some((found, total.into_inner()))
    }
    #[allow(clippy::too_many_arguments)]
    fn search_part(&self, from: usize, to: usize, words: &[&str], keep: usize, total: &AtomicUsize, current: &AtomicUsize, mine: usize) -> Option<Vec<(i32, u32)>> {
        let start = self.entries[from].low as usize;
        let end = self.entries.get(to).map_or(self.low.len(), |e| e.low as usize);
        let text = &self.low[start..end];
        let finders: Vec<_> = words.iter().map(|w| memmem::Finder::new(*w)).collect();
        let mut best: Vec<(i32, u32)> = Vec::with_capacity(keep * 2);
        let (mut floor, mut count) = (i32::MIN, 0usize);
        for (k, finder) in finders.iter().enumerate() {
            let (mut at, mut i) = (0, from);
            let mut steps = 0u32;
            while let Some(hit) = finder.find(&text[at..]) {
                steps += 1;
                if steps % 4096 == 0 && current.load(Relaxed) != mine {
                    return None;
                }
                let pos = (start + at + hit) as u32;
                // Hits come in order: look ahead a little before halving the rest.
                let mut far = 1;
                while i + far < to && self.entries[i + far].low <= pos {
                    far *= 2;
                }
                i += self.entries[i..(i + far).min(to)].partition_point(|e| e.low <= pos) - 1;
                let name = self.low_of(i);
                at = self.entries[i].low as usize + name.len() + 1 - start;
                // Already counted under an earlier word.
                if !finders[..k].iter().any(|f| f.find(name).is_some())
                    && let Some(score) = self.score(i, name, words, &finders)
                {
                    count += 1;
                    if score > floor {
                        best.push((score, i as u32));
                        if best.len() >= keep * 2 {
                            best.select_nth_unstable_by_key(keep - 1, |(s, i)| (std::cmp::Reverse(*s), *i));
                            best.truncate(keep);
                            floor = best[keep - 1].0;
                        }
                    }
                }
                if at >= text.len() {
                    break;
                }
            }
        }
        total.fetch_add(count, Relaxed);
        Some(best)
    }
    fn score(&self, i: usize, name: &[u8], words: &[&str], finders: &[memmem::Finder]) -> Option<i32> {
        let e = self.entries[i];
        let mut score = e.weight as i32 + if e.dir { 5 } else { 0 } - (name.len().min(80) / 3) as i32;
        let stem = name.iter().rposition(|b| *b == b'.').filter(|p| *p > 0 && !e.dir).map_or(name.len(), |p| p);
        for (w, f) in words.iter().zip(finders) {
            score += match f.find(name) {
                Some(0) if w.len() == name.len() || w.len() == stem => 120,
                Some(0) => 60,
                Some(p) if !name[p - 1].is_ascii_alphanumeric() => 35,
                Some(_) => 10,
                None => {
                    let mut up = e.parent;
                    loop {
                        if up == NONE {
                            return None;
                        }
                        if f.find(self.low_of(up as usize)).is_some() {
                            break 5;
                        }
                        up = self.entries[up as usize].parent;
                    }
                }
            };
        }
        Some(score)
    }

    /* ---------- saving ---------- */
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("tmp");
        let mut f = io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        f.write_all(MAGIC)?;
        for n in [self.entries.len(), self.low.len(), self.names.len()] {
            f.write_all(&(n as u64).to_le_bytes())?;
        }
        for e in &self.entries {
            f.write_all(&e.parent.to_le_bytes())?;
            f.write_all(&e.low.to_le_bytes())?;
            f.write_all(&e.name.to_le_bytes())?;
            f.write_all(&[e.weight as u8, e.dir as u8])?;
        }
        f.write_all(&self.low)?;
        f.write_all(&self.names)?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(tmp, path)
    }
    /// Checks everything it reads: a damaged file is simply not used.
    pub fn load(path: &Path) -> Option<Self> {
        let mut d = vec![];
        std::fs::File::open(path).ok()?.read_to_end(&mut d).ok()?;
        let rest = d.strip_prefix(MAGIC)?;
        let n = |k: usize| Some(u64::from_le_bytes(rest.get(k * 8..k * 8 + 8)?.try_into().ok()?) as usize);
        let (count, low, names) = (n(0)?, n(1)?, n(2)?);
        let rest = &rest[24..];
        let table = count.checked_mul(14)?;
        if rest.len() != table.checked_add(low)?.checked_add(names)? {
            return None;
        }
        let word = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let mut x = Index { entries: Vec::with_capacity(count), low: rest[table..table + low].to_vec(), names: rest[table + low..].to_vec(), dirs: HashMap::new() };
        let mut hashes = vec![SEED; count];
        let mut next = 0;
        for (i, b) in rest[..table].chunks_exact(14).enumerate() {
            let e = Entry { parent: word(b), low: word(&b[4..]), name: word(&b[8..]), weight: b[12] as i8, dir: b[13] != 0 };
            let len = memchr::memchr(b'\n', x.low.get(next..)?)?;
            if e.low as usize != next || (e.parent != NONE && e.parent as usize >= i) || (e.name != NONE && e.name as usize >= x.names.len()) {
                return None;
            }
            if e.dir {
                let up = if e.parent == NONE { SEED } else { hashes[e.parent as usize] };
                hashes[i] = hash(up, &x.low[next..next + len]);
                x.dirs.insert(hashes[i], i as u32);
            }
            x.entries.push(e);
            next += len + 1;
        }
        (next == x.low.len()).then_some(x)
    }
}
const MAGIC: &[u8] = b"DUCKSRCH1\n";

/* ---------- reading the disks ---------- */
struct Job {
    path: PathBuf,
    id: u32,
    hash: u64,
}
/// Reads whole folders into `index` with several threads. It can be searched meanwhile.
pub fn scan(index: &RwLock<Index>, roots: &[PathBuf], threads: usize, progress: &AtomicU32) {
    let mut first = vec![];
    for r in roots {
        let name = r.to_string_lossy().trim_end_matches('\\').to_string();
        if let Some((id, hash)) = index.write().unwrap().add(NONE, SEED, &name, &simple(&name), true) {
            first.push(Job { path: r.clone(), id, hash });
        }
    }
    work(index, first, threads, progress);
}
fn work(index: &RwLock<Index>, first: Vec<Job>, threads: usize, progress: &AtomicU32) {
    // Waiting folders, and how many are being read right now.
    let queue = Mutex::new((first, 0usize));
    let more = Condvar::new();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                background();
                loop {
                    let mut q = queue.lock().unwrap();
                    let job = loop {
                        if let Some(j) = q.0.pop() {
                            break j;
                        }
                        if q.1 == 0 {
                            more.notify_all();
                            return;
                        }
                        q = more.wait(q).unwrap();
                    };
                    q.1 += 1;
                    drop(q);
                    let found = read(index, &job, progress);
                    let mut q = queue.lock().unwrap();
                    q.1 -= 1;
                    q.0.extend(found);
                    more.notify_all();
                }
            });
        }
    });
}
/// Adds the contents of one folder and returns the folders in it.
fn read(index: &RwLock<Index>, job: &Job, progress: &AtomicU32) -> Vec<Job> {
    let Ok(dir) = std::fs::read_dir(&job.path) else { return vec![] };
    let items: Vec<(String, String, bool)> = dir
        .flatten()
        .filter_map(|e| {
            let t = e.file_type().ok()?; // links are not folders here, so nothing is read twice
            let name = e.file_name().to_string_lossy().into_owned();
            Some((simple(&name), name, t.is_dir()))
        })
        .collect();
    let mut jobs = vec![];
    let mut x = index.write().unwrap();
    for (low, name, dir) in &items {
        if let Some((id, hash)) = x.add(job.id, job.hash, name, low, *dir)
            && *dir
        {
            jobs.push(Job { path: job.path.join(name), id, hash });
        }
    }
    drop(x);
    progress.fetch_add(items.len() as u32, Relaxed);
    jobs
}
/// A file or folder appeared. Folders are read completely.
pub fn appeared(index: &RwLock<Index>, path: &Path) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return };
    let Ok(meta) = std::fs::symlink_metadata(path) else { return }; // already gone
    let name = name.to_string_lossy().into_owned();
    let low = simple(&name);
    let up = parent.to_string_lossy().trim_end_matches('\\').split('\\').fold(SEED, |h, p| hash(h, simple(p).as_bytes()));
    let mut x = index.write().unwrap();
    let Some(id) = x.dirs.get(&up).copied() else { return }; // inside a skipped folder
    let dir = meta.is_dir();
    if dir && x.dirs.contains_key(&hash(up, low.as_bytes())) {
        return;
    }
    let Some((id, hash)) = x.add(id, up, &name, &low, dir) else { return };
    drop(x);
    if dir {
        work(index, vec![Job { path: path.into(), id, hash }], 1, &AtomicU32::new(0));
    }
}
/// Windows keeps freed memory for later use. After reading the disks there is no later use.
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
/// Let everything else on the computer go first.
pub fn background() {
    use windows::Win32::System::Threading::*;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn tree(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ducksearch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for f in ["Muzyka/Żółw remix.flp", "Muzyka/zolwie.txt", "Muzyka/Beaty/logo.png", "Praca/logo.png", "Praca/raport Logo.pdf", "node_modules/logo.js", "WinSxS/logo.dll", "a.b/plik"] {
            let p = d.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "").unwrap();
        }
        d
    }
    fn index(d: &Path) -> RwLock<Index> {
        let x = RwLock::new(Index::default());
        scan(&x, &[d.to_path_buf()], 4, &AtomicU32::new(0));
        x
    }
    fn names(x: &Index, q: &str) -> Vec<String> {
        x.search(q, 20, &AtomicUsize::new(1), 1).unwrap().0.into_iter().map(|f| f.name).collect()
    }
    #[test]
    fn finds_and_ranks() {
        let d = tree("find");
        let x = index(&d);
        let x = x.read().unwrap();
        assert_eq!(names(&x, "zolw"), ["zolwie.txt", "Żółw remix.flp"]);
        assert_eq!(names(&x, "ŻÓŁW REMIX"), ["Żółw remix.flp"]);
        let l = names(&x, "logo");
        assert_eq!(l.len(), 4, "{l:?}"); // not the one in WinSxS
        assert_eq!(l.last().unwrap(), "raport Logo.pdf"); // exact names come first
        let f = x.search("beaty logo", 20, &AtomicUsize::new(1), 1).unwrap();
        assert_eq!((f.0.len(), f.1), (1, 1));
        assert_eq!(f.0[0].path(), d.join("Muzyka\\Beaty\\logo.png").to_string_lossy());
        assert!(names(&x, "logo nothing").is_empty() && names(&x, "  ").is_empty());
        assert!(x.search("o", 20, &AtomicUsize::new(2), 1).is_some()); // too short to be interrupted
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn survives_saving_damage_and_changes() {
        let d = tree("save");
        let x = index(&d);
        let file = d.join("i.bin");
        x.read().unwrap().save(&file).unwrap();
        let y = Index::load(&file).unwrap();
        for q in ["logo", "zolw", "plik", "e"] {
            assert_eq!(names(&x.read().unwrap(), q), names(&y, q));
        }
        // new files can be placed in a loaded index, and a new folder brings its contents
        let y = RwLock::new(y);
        fs::create_dir_all(d.join("Praca/Nowy Folder/x")).unwrap();
        fs::write(d.join("Praca/Nowy Folder/x/świeży.txt"), "").unwrap();
        appeared(&y, &d.join("Praca/Nowy Folder"));
        appeared(&y, &d.join("Praca/Nowy Folder"));
        appeared(&y, &d.join("WinSxS/new.dll"));
        assert_eq!(names(&y.read().unwrap(), "swiezy"), ["świeży.txt"]);
        let good = fs::read(&file).unwrap();
        for cut in [0, 5, 20, 40, good.len() / 2, good.len() - 1] {
            fs::write(&file, &good[..cut]).unwrap();
            assert!(Index::load(&file).is_none());
        }
        for i in (10..good.len()).step_by(7) {
            let mut b = good.clone();
            b[i] ^= 0xff;
            fs::write(&file, &b).unwrap();
            if let Some(x) = Index::load(&file) {
                names(&x, "logo"); // whatever it finds, it must not crash
            }
        }
        fs::remove_dir_all(d).unwrap();
    }
}

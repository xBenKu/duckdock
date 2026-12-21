//! Every file name on the disks, kept in memory and searched in parallel.
use memchr::memmem;
use std::collections::HashMap;
use std::io::{self, Write};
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

/// Any bytes make a valid one, so a table of them can be used straight from a file.
#[derive(Clone, Copy)]
#[repr(C)]
struct Entry {
    parent: u32,
    /// Where the name starts in `low`. It ends at the next line break.
    low: u32,
    /// Where the original spelling starts in `names`, or NONE if it is the same.
    name: u32,
    weight: i8,
    dir: u8,
    unused: [u8; 2],
}
/// Names come in two parts. Nearly all are in the saved file, which Windows shows to the program
/// as if it were memory: it is read where needed, and Windows can take the space back any time.
/// Names that appeared since then are kept in real memory. Numbers go on from one part to the other.
#[derive(Default)]
pub struct Index {
    disk: Option<Disk>,
    entries: Vec<Entry>,
    /// Simplified names, one per line.
    low: Vec<u8>,
    names: Vec<u8>,
    /// Folders by a hash of their path, to place new files.
    dirs: HashMap<u64, u32>,
}
/// One part, wherever it is kept.
#[derive(Clone, Copy)]
struct Part<'a> {
    entries: &'a [Entry],
    low: &'a [u8],
    names: &'a [u8],
}
impl<'a> Part<'a> {
    /// A damaged file may hold any numbers, so nothing here trusts them.
    fn low_of(&self, i: usize) -> &'a [u8] {
        let a = self.entries[i].low as usize;
        let b = self.entries.get(i + 1).map_or(self.low.len(), |e| e.low as usize);
        self.low.get(a..b.wrapping_sub(1)).unwrap_or_default()
    }
    fn name_of(&self, i: usize) -> &'a [u8] {
        match self.entries[i].name {
            NONE => self.low_of(i),
            a => {
                let s = self.names.get(a as usize..).unwrap_or_default();
                &s[..memchr::memchr(b'\n', s).unwrap_or(s.len())]
            }
        }
    }
}
/// Both parts together.
#[derive(Clone, Copy)]
struct View<'a> {
    disk: Part<'a>,
    new: Part<'a>,
}
impl<'a> View<'a> {
    fn at(&self, i: usize) -> (&Part<'a>, usize) {
        let n = self.disk.entries.len();
        if i < n { (&self.disk, i) } else { (&self.new, i - n) }
    }
    fn entry(&self, i: usize) -> Entry {
        let (p, i) = self.at(i);
        p.entries[i]
    }
    /// The folder it is in. Always an earlier one, so going up comes to an end.
    fn parent(&self, i: usize) -> Option<usize> {
        Some(self.entry(i).parent as usize).filter(|p| *p < i)
    }
    fn low_of(&self, i: usize) -> &'a [u8] {
        let (p, i) = self.at(i);
        p.low_of(i)
    }
    fn name_of(&self, i: usize) -> &'a [u8] {
        let (p, i) = self.at(i);
        p.name_of(i)
    }
    fn path_of(&self, i: usize) -> String {
        let mut parts = vec![];
        let mut next = Some(i);
        while let Some(i) = next {
            parts.push(String::from_utf8_lossy(self.name_of(i)).into_owned());
            next = self.parent(i);
        }
        parts.reverse();
        let p = parts.join("\\");
        if p.ends_with(':') { p + "\\" } else { p }
    }
}

/// The saved file as memory: a header, the table, the folders (hashes in order, then their
/// numbers), the simplified names and the original spellings.
struct Disk {
    start: *const u8,
    entries: usize,
    dirs: usize,
    low: usize,
    names: usize,
}
// SAFETY: nothing writes to it, and Windows refuses to let others change a file in use this way.
unsafe impl Send for Disk {}
unsafe impl Sync for Disk {}
const HEAD: usize = 64;
impl Disk {
    fn open(path: &Path) -> Option<Self> {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::{Foundation::*, Storage::FileSystem::*, System::Memory::*};
        let f = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(path).ok()?;
        let size = f.metadata().ok()?.len() as usize;
        if size < HEAD {
            return None;
        }
        // SAFETY: the view is read only, as long as the file, and ends in `drop`.
        let start = unsafe {
            let m = CreateFileMappingW(HANDLE(f.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
            let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, size);
            let _ = CloseHandle(m); // the view keeps it open
            v.Value as *const u8
        };
        if start.is_null() {
            return None;
        }
        let mut d = Self { start, entries: 0, dirs: 0, low: 0, names: 0 };
        let head = unsafe { std::slice::from_raw_parts(start, HEAD) };
        let n = |k: usize| u64::from_le_bytes(head[16 + k * 8..24 + k * 8].try_into().unwrap()) as usize;
        let (entries, dirs, low, names) = (n(0), n(1), n(2), n(3));
        let want = entries.checked_mul(16)?.checked_add(dirs.checked_mul(12)?)?.checked_add(low)?.checked_add(names)?.checked_add(HEAD)?;
        if &head[..MAGIC.len()] != MAGIC || want != size || entries >= NONE as usize {
            return None;
        }
        (d.entries, d.dirs, d.low, d.names) = (entries, dirs, low, names);
        Some(d)
    }
    /// SAFETY: `open` made sure that all parts are inside the file. They start at multiples of 8.
    unsafe fn slice<T>(&self, at: usize, n: usize) -> &[T] {
        unsafe { std::slice::from_raw_parts(self.start.add(at) as *const T, n) }
    }
    fn part(&self) -> Part<'_> {
        let low = HEAD + self.entries * 16 + self.dirs * 12;
        unsafe { Part { entries: self.slice(HEAD, self.entries), low: self.slice(low, self.low), names: self.slice(low + self.low, self.names) } }
    }
    fn dir(&self, hash: u64) -> Option<u32> {
        let at = HEAD + self.entries * 16;
        let hashes: &[u64] = unsafe { self.slice(at, self.dirs) };
        let k = hashes.binary_search(&hash).ok()?;
        let id = unsafe { self.slice::<u32>(at + self.dirs * 8, self.dirs) }[k];
        Some(id).filter(|i| (*i as usize) < self.entries)
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        use windows::Win32::System::Memory::*;
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.start as *mut _ });
        }
    }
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
    fn view(&self) -> View<'_> {
        let none = Part { entries: &[], low: &[], names: &[] };
        View { disk: self.disk.as_ref().map_or(none, Disk::part), new: Part { entries: &self.entries, low: &self.low, names: &self.names } }
    }
    pub fn len(&self) -> usize {
        self.disk.as_ref().map_or(0, |d| d.entries) + self.entries.len()
    }
    /// Real memory, without the file.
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
    fn dir(&self, hash: u64) -> Option<u32> {
        self.dirs.get(&hash).copied().or_else(|| self.disk.as_ref()?.dir(hash))
    }
    /// Adds one name. `None` when it belongs to a skipped folder or the index is full.
    fn add(&mut self, parent: u32, parent_hash: u64, name: &str, low: &str, dir: bool) -> Option<(u32, u64)> {
        if (dir && SKIP.contains(&low)) || self.low.len() + low.len() + 1 >= NONE as usize || self.len() + 1 >= NONE as usize {
            return None;
        }
        room(&mut self.entries, 1);
        room(&mut self.low, low.len() + 1);
        room(&mut self.names, name.len() + 1);
        let i = self.len() as u32;
        let base = if parent == NONE { 0 } else { self.view().entry(parent as usize).weight as i32 };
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
        self.entries.push(Entry { parent, low: self.low.len() as u32, name: name_at, weight: (base + own).clamp(-60, 50) as i8, dir: dir as u8, unused: [0; 2] });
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
        if words.is_empty() || self.len() == 0 {
            return Some((vec![], 0));
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12);
        let v = self.view();
        let step = self.len().div_ceil(threads).max(1);
        let total = AtomicUsize::new(0);
        let parts: Vec<Option<Vec<(i32, u32)>>> = std::thread::scope(|s| {
            fn split(p: Part<'_>, first: usize, step: usize) -> impl Iterator<Item = (Part<'_>, usize, usize, usize)> {
                (0..p.entries.len()).step_by(step).map(move |from| (p, first, from, (from + step).min(p.entries.len())))
            }
            let jobs: Vec<_> = split(v.disk, 0, step)
                .chain(split(v.new, v.disk.entries.len(), step))
                .map(|(p, first, from, to)| {
                    let (words, total, v) = (&words, &total, &v);
                    s.spawn(move || v.search_part(p, first, from, to, words, keep, total, current, mine))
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
                let i = i as usize;
                let parent = v.parent(i).map_or(String::new(), |p| v.path_of(p));
                Found { name: String::from_utf8_lossy(v.name_of(i)).into_owned(), parent, dir: v.entry(i).dir != 0, score }
            })
            .collect();
        Some((found, total.into_inner()))
    }
}
impl View<'_> {
    /// `from` and `to` count inside `part`, whose first name has the number `first`.
    #[allow(clippy::too_many_arguments)]
    fn search_part(&self, part: Part, first: usize, from: usize, to: usize, words: &[&str], keep: usize, total: &AtomicUsize, current: &AtomicUsize, mine: usize) -> Option<Vec<(i32, u32)>> {
        let entries = part.entries;
        let start = entries[from].low as usize;
        let end = entries.get(to).map_or(part.low.len(), |e| e.low as usize);
        let text = part.low.get(start..end).unwrap_or_default();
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
                while i + far < to && entries[i + far].low <= pos {
                    far *= 2;
                }
                i += entries[i..(i + far).min(to)].partition_point(|e| e.low <= pos).saturating_sub(1);
                let name = part.low_of(i);
                // Always onwards, whatever a damaged file says.
                at = (entries[i].low as usize + name.len() + 1).saturating_sub(start).max(at + hit + 1);
                // Already counted under an earlier word.
                if !finders[..k].iter().any(|f| f.find(name).is_some())
                    && let Some(score) = self.score(first + i, name, words, &finders)
                {
                    count += 1;
                    if score > floor {
                        best.push((score, (first + i) as u32));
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
        let e = self.entry(i);
        let dir = e.dir != 0;
        let mut score = e.weight as i32 + if dir { 5 } else { 0 } - (name.len().min(80) / 3) as i32;
        let stem = name.iter().rposition(|b| *b == b'.').filter(|p| *p > 0 && !dir).map_or(name.len(), |p| p);
        for (w, f) in words.iter().zip(finders) {
            score += match f.find(name) {
                Some(0) if w.len() == name.len() || w.len() == stem => 120,
                Some(0) => 60,
                Some(p) if !name[p - 1].is_ascii_alphanumeric() => 35,
                Some(_) => 10,
                None => {
                    let mut up = self.parent(i)?;
                    while f.find(self.low_of(up)).is_none() {
                        up = self.parent(up)?;
                    }
                    5
                }
            };
        }
        Some(score)
    }

}

/* ---------- saving ---------- */
const MAGIC: &[u8] = b"DUCKSRCH2\n";
impl Index {
    /// Writes a complete, new index. Returns how much of each list is in the file.
    pub fn save(&self, path: &Path) -> io::Result<(usize, usize, usize)> {
        assert!(self.disk.is_none(), "only an index that was read just now is complete");
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("tmp");
        let mut f = io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        let mut head = [0u8; HEAD];
        head[..MAGIC.len()].copy_from_slice(MAGIC);
        for (k, n) in [self.entries.len(), self.dirs.len(), self.low.len(), self.names.len()].into_iter().enumerate() {
            head[16 + k * 8..24 + k * 8].copy_from_slice(&(n as u64).to_le_bytes());
        }
        f.write_all(&head)?;
        for e in &self.entries {
            f.write_all(&e.parent.to_le_bytes())?;
            f.write_all(&e.low.to_le_bytes())?;
            f.write_all(&e.name.to_le_bytes())?;
            f.write_all(&[e.weight as u8, e.dir, 0, 0])?;
        }
        let mut dirs: Vec<(u64, u32)> = self.dirs.iter().map(|(h, i)| (*h, *i)).collect();
        dirs.sort_unstable();
        for (h, _) in &dirs {
            f.write_all(&h.to_le_bytes())?;
        }
        for (_, i) in &dirs {
            f.write_all(&i.to_le_bytes())?;
        }
        f.write_all(&self.low)?;
        f.write_all(&self.names)?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(tmp, path)?;
        Ok((self.entries.len(), self.low.len(), self.names.len()))
    }
    /// Uses the file without reading it. A damaged one is not used, or finds nonsense until the
    /// disks are read again, but never does harm.
    pub fn load(path: &Path) -> Option<Self> {
        Some(Index { disk: Some(Disk::open(path)?), ..Default::default() })
    }
}
/// Saves a new index and gives its memory back. Names that appear meanwhile stay in memory.
pub fn settle(index: &RwLock<Index>, path: &Path) -> io::Result<()> {
    let (entries, low, names) = index.read().unwrap().save(path)?;
    let disk = Disk::open(path).ok_or_else(|| io::Error::other("the saved index cannot be read"))?;
    let mut x = index.write().unwrap();
    let mut rest = Index { disk: Some(disk), low: x.low[low..].to_vec(), names: x.names[names..].to_vec(), ..Default::default() };
    rest.entries = x.entries[entries..].iter().map(|e| Entry { low: e.low - low as u32, name: if e.name == NONE { NONE } else { e.name - names as u32 }, ..*e }).collect();
    rest.dirs = x.dirs.iter().filter(|(_, i)| **i as usize >= entries).map(|(h, i)| (*h, *i)).collect();
    *x = rest;
    Ok(())
}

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
    let Some(id) = x.dir(up) else { return }; // inside a skipped folder
    let dir = meta.is_dir();
    if dir && x.dir(hash(up, low.as_bytes())).is_some() {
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
    rest();
}
/// Tells Windows that nothing here is needed soon.
pub fn rest() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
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
        let size = y.len();
        let y = RwLock::new(y);
        fs::create_dir_all(d.join("Praca/Nowy Folder/x")).unwrap();
        fs::write(d.join("Praca/Nowy Folder/x/świeży.txt"), "").unwrap();
        appeared(&y, &d.join("Praca/Nowy Folder"));
        appeared(&y, &d.join("Praca/Nowy Folder"));
        appeared(&y, &d.join("WinSxS/new.dll"));
        assert_eq!(names(&y.read().unwrap(), "swiezy"), ["świeży.txt"]);
        // the same while a new index moves to its file
        settle(&x, &file.with_extension("two")).unwrap();
        assert!(x.read().unwrap().bytes() == 0 && x.read().unwrap().len() == size);
        appeared(&x, &d.join("Praca/Nowy Folder"));
        assert_eq!(names(&x.read().unwrap(), "swiezy praca"), ["świeży.txt"]);
        assert_eq!(names(&x.read().unwrap(), "logo"), names(&y.read().unwrap(), "logo"));
        drop((x, y)); // a file in use cannot be damaged
        let good = fs::read(&file).unwrap();
        for cut in [0, 5, 20, 63, good.len() / 2, good.len() - 1] {
            fs::write(&file, &good[..cut]).unwrap();
            assert!(Index::load(&file).is_none());
        }
        for i in (0..good.len()).step_by(3) {
            let mut b = good.clone();
            b[i] ^= 0xff;
            fs::write(&file, &b).unwrap();
            if let Some(x) = Index::load(&file) {
                for q in ["logo", "o", "praca logo"] {
                    names(&x, q); // whatever it finds, it must not crash
                }
            }
        }
        fs::remove_dir_all(d).unwrap();
    }
}

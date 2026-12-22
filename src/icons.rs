//! Icons saved between starts. Getting them from Windows took over a second of processor time.
use crate::canvas::Img;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"DUCKICON1\n";
/// A program can change its icon without touching the shortcut, so nothing is kept for long.
const KEEP: u64 = 3 * 86400;
const MAX: usize = 2000;

struct Saved {
    /// Changes with the file.
    stamp: u64,
    when: u64,
    img: Img,
}
pub struct Cache {
    file: PathBuf,
    icons: HashMap<(String, u32), Saved>,
    changed: bool,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// None for things that must not be saved: the Recycle Bin shows whether it is full.
pub fn stamp(path: &str) -> Option<u64> {
    if path.starts_with("::") {
        return None;
    }
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some(t ^ m.len().rotate_left(40))
}

impl Cache {
    pub fn load(file: PathBuf) -> Self {
        let icons = std::fs::read(&file).ok().and_then(|d| Self::read(&d)).unwrap_or_default();
        Self { file, icons, changed: false }
    }
    fn read(d: &[u8]) -> Option<HashMap<(String, u32), Saved>> {
        let mut rest = d.strip_prefix(MAGIC)?;
        let mut take = |n: usize| {
            let (a, b) = rest.split_at_checked(n)?;
            rest = b;
            Some(a)
        };
        let mut out = HashMap::new();
        let count = u32::from_le_bytes(take(4)?.try_into().ok()?);
        for _ in 0..count {
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            let key = String::from_utf8(take(len)?.to_vec()).ok()?;
            let stamp = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let when = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?);
            if !(1..=1024).contains(&n) {
                return None;
            }
            let px = take((n * n * 4) as usize)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            out.insert((key, n), Saved { stamp, when, img: Img { n: n as usize, px } });
        }
        Some(out)
    }
    pub fn get(&self, key: &str, n: i32, stamp: u64, now: u64) -> Option<Img> {
        let s = self.icons.get(&(key.to_string(), n as u32))?;
        (s.stamp == stamp && now.saturating_sub(s.when) < KEEP).then(|| s.img.clone())
    }
    pub fn put(&mut self, key: &str, n: i32, stamp: u64, now: u64, img: &Img) {
        self.icons.insert((key.to_string(), n as u32), Saved { stamp, when: now, img: img.clone() });
        self.changed = true;
    }
    /// Writes to a temporary file first. Does nothing if nothing is new.
    pub fn save(&mut self, now: u64) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        self.icons.retain(|_, s| now.saturating_sub(s.when) < KEEP);
        let mut d = MAGIC.to_vec();
        d.extend((self.icons.len().min(MAX) as u32).to_le_bytes());
        for ((key, n), s) in self.icons.iter().take(MAX) {
            d.extend((key.len() as u32).to_le_bytes());
            d.extend(key.as_bytes());
            d.extend(s.stamp.to_le_bytes());
            d.extend(s.when.to_le_bytes());
            d.extend(n.to_le_bytes());
            s.img.px.iter().for_each(|p| d.extend(p.to_le_bytes()));
        }
        let tmp = self.file.with_extension("tmp");
        if let Err(e) = std::fs::write(&tmp, d).and_then(|_| std::fs::rename(&tmp, &self.file)) {
            eprintln!("could not save icons: {e}");
        }
    }
}

/// Gets new icons from Windows in a small process of its own. Windows keeps every icon it ever
/// handed out until the process ends, about 50 KB each, so this one ends when nothing is asked for.
#[derive(Default)]
pub struct Fetcher {
    child: Option<(Child, ChildStdin, BufReader<ChildStdout>)>,
    /// It does not work here: fetch in this process instead.
    failed: bool,
}
impl Fetcher {
    pub fn get(&mut self, path: &str, n: i32) -> Option<Img> {
        if !self.failed {
            match self.ask(path, n) {
                Ok(img) => return img,
                Err(e) => {
                    eprintln!("icons are fetched without a helper: {e}");
                    self.failed = true;
                    self.stop();
                }
            }
        }
        crate::shell::icon(path, n)
    }
    fn ask(&mut self, path: &str, n: i32) -> std::io::Result<Option<Img>> {
        use std::os::windows::process::CommandExt;
        if self.child.is_none() {
            let mut c = Command::new(std::env::current_exe()?)
                .arg("--icons")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000) // no console window
                .spawn()?;
            let (i, o) = (c.stdin.take().unwrap(), c.stdout.take().unwrap());
            self.child = Some((c, i, BufReader::new(o)));
        }
        let (_, to, from) = self.child.as_mut().unwrap();
        to.write_all(format!("{n}\t{path}\n").as_bytes())?;
        let mut head = [0; 4];
        from.read_exact(&mut head)?;
        let got = u32::from_le_bytes(head) as usize;
        if got == 0 {
            return Ok(None);
        }
        if got != n as usize {
            return Err(std::io::Error::other("unexpected answer"));
        }
        let mut px = vec![0; got * got * 4];
        from.read_exact(&mut px)?;
        Ok(Some(Img { n: got, px: px.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect() }))
    }
    /// Closing its input ends the helper.
    fn stop(&mut self) {
        if let Some((mut c, to, _)) = self.child.take() {
            drop(to);
            std::thread::spawn(move || c.wait());
        }
    }
}
impl Drop for Fetcher {
    fn drop(&mut self) {
        self.stop();
    }
}
/// The helper's side: one line per icon in, its size and pixels out. Size 0 means there is none.
pub fn serve(asked: impl BufRead, mut out: impl Write) {
    unsafe {
        use windows::Win32::System::Com::*;
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for line in asked.lines() {
        let Ok(line) = line else { break };
        let img = line.split_once('\t').and_then(|(n, path)| crate::shell::icon(path, n.parse().ok().filter(|n| (1..=1024).contains(n))?));
        let mut d = img.as_ref().map_or(0, |i| i.n as u32).to_le_bytes().to_vec();
        img.iter().flat_map(|i| &i.px).for_each(|p| d.extend(p.to_le_bytes()));
        if out.write_all(&d).and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_icons_until_something_changes() {
        let file = std::env::temp_dir().join(format!("duckdock-icons-{}.bin", std::process::id()));
        let img = Img { n: 48, px: (0..48 * 48).collect() };
        let mut c = Cache::load(file.clone());
        c.put("C:\\Żaba.lnk", 48, 7, 1000, &img);
        c.save(1000);
        let c = Cache::load(file.clone());
        assert_eq!(c.get("C:\\Żaba.lnk", 48, 7, 2000).unwrap().px, img.px);
        assert!(c.get("C:\\Żaba.lnk", 64, 7, 2000).is_none()); // other size
        assert!(c.get("C:\\Żaba.lnk", 48, 8, 2000).is_none()); // the file changed
        assert!(c.get("C:\\Żaba.lnk", 48, 7, 1000 + KEEP).is_none()); // too old
        let good = std::fs::read(&file).unwrap();
        for n in [0, 5, 12, 30, good.len() - 1] {
            std::fs::write(&file, &good[..n]).unwrap();
            assert!(Cache::load(file.clone()).icons.is_empty());
        }
        // the helper answers every line, also one it cannot serve
        let mut out = vec![];
        serve(&b"16\tC:\\Windows\\System32\\notepad.exe\nnonsense\n0\tC:\\\n16\tC:\\no such file\n"[..], &mut out);
        assert_eq!((out.len(), out[0]), (4 + 16 * 16 * 4 + 12, 16));
        assert!(out[out.len() - 12..].iter().all(|b| *b == 0));
        std::fs::remove_file(file).unwrap();
        assert!(stamp("::{645FF040-5081-101B-9F08-00AA002F954E}").is_none());
    }
}

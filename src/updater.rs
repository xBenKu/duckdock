//! Updates from GitHub releases. A new version is downloaded next to the running one, checked,
//! and swapped in when DUCKDOCK starts.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const REPO: &str = "xBenKu/duckdock";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Changes listed in the note on the desktop.
const NOTES: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
    pub exe: Option<Asset>,
    /// Programs of plugins, by file name.
    pub plugins: Vec<(String, Asset)>,
}

/// The last number is for test versions: 0.5.0-rc.1 comes before rc.2, and both before 0.5.0.
fn parts(v: &str) -> [u64; 4] {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next().unwrap_or(v);
    let (main, test) = v.split_once('-').map_or((v, None), |(a, b)| (a, Some(b)));
    let mut n = main.split('.').map(|p| p.parse().unwrap_or(0));
    let test = test.map_or(u64::MAX, |t| t.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0));
    [n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0), test]
}
pub fn newer(version: &str, than: &str) -> bool {
    parts(version) > parts(than)
}
/// The list items of release notes, without Markdown.
pub fn summary(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).or_else(|| l.strip_prefix("+ ")))
        .map(|l| l.replace("**", "").replace('`', ""))
        .map(|l| if l.chars().count() > 90 { l.chars().take(89).collect::<String>() + "…" } else { l })
        .take(NOTES)
        .collect()
}
pub fn parse(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    if v["draft"] == true || v["prerelease"] == true {
        return None;
    }
    let read = |a: &Value| {
        let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase);
        Some((a["name"].as_str()?.to_lowercase(), Asset { url: a["url"].as_str()?.into(), size: a["size"].as_u64()?, sha256 }))
    };
    let mut assets: Vec<(String, Asset)> = v["assets"].as_array().map_or(vec![], |a| a.iter().filter_map(read).collect());
    let exe = assets.iter().position(|a| a.0 == "duckdock.exe").map(|i| assets.remove(i).1);
    Some(Release {
        version: v["tag_name"].as_str()?.trim_start_matches(['v', 'V']).into(),
        notes: summary(v["body"].as_str().unwrap_or_default()),
        exe,
        plugins: assets.into_iter().filter(|a| a.0.ends_with(".exe")).collect(),
    })
}

/// The login of the GitHub command line tool, needed while the repository is private.
fn token() -> Option<String> {
    for gh in ["gh", "C:\\Program Files\\GitHub CLI\\gh.exe"] {
        if let Ok(o) = Command::new(gh).args(["auth", "token"]).creation_flags(0x0800_0000).output()
            && o.status.success()
        {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}
/// Windows' own curl. Headers go through standard input, so the login is not visible to other programs.
fn curl(url: &str, accept: &str, to: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut headers = format!("Accept: {accept}\nUser-Agent: DUCKDOCK/{VERSION}\nX-GitHub-Api-Version: 2022-11-28\n");
    if url.starts_with("https://api.github.com/")
        && let Some(t) = token()
    {
        headers += &format!("Authorization: Bearer {t}\n");
    }
    let mut c = Command::new("C:\\Windows\\System32\\curl.exe");
    c.args(["-fsSL", "--max-time", "300", "-H", "@-", url]).creation_flags(0x0800_0000);
    if let Some(p) = to {
        c.arg("-o").arg(p);
    }
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(headers.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if why.contains("404") { "no release found (a private repository needs the GitHub CLI login)".into() } else { why });
    }
    Ok(out.stdout)
}
/// The newest release, or what DUCKDOCK_UPDATE_FEED points to in a debug build.
pub fn latest() -> Result<Release, String> {
    #[cfg(debug_assertions)]
    if let Some(f) = std::env::var_os("DUCKDOCK_UPDATE_FEED") {
        return std::fs::read_to_string(f).ok().and_then(|j| parse(&j)).ok_or_else(|| "bad feed".into());
    }
    #[cfg(debug_assertions)]
    return Err("test builds do not update".into());
    #[allow(unreachable_code)]
    let json = curl(&format!("https://api.github.com/repos/{REPO}/releases/latest"), "application/vnd.github+json", None)?;
    parse(&String::from_utf8_lossy(&json)).ok_or_else(|| "the newest release could not be read".into())
}
/// Downloads to `<name>.new.exe` next to `target` and checks it. Nothing is replaced yet.
pub fn download(a: &Asset, target: &Path) -> Result<PathBuf, String> {
    let new = staged(target);
    let part = new.with_extension("part");
    curl(&a.url, "application/octet-stream", Some(&part))?;
    let check = (|| {
        let data = std::fs::read(&part).map_err(|e| e.to_string())?;
        if data.len() as u64 != a.size || !data.starts_with(b"MZ") {
            return Err("the download is incomplete".to_string());
        }
        if let Some(want) = &a.sha256 {
            let got: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
            if &got != want {
                return Err("the download does not match its checksum".into());
            }
        }
        std::fs::rename(&part, &new).map_err(|e| e.to_string())
    })();
    if check.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    check.map(|_| new)
}
pub fn staged(target: &Path) -> PathBuf {
    target.with_extension("new.exe")
}
/// Puts a downloaded version in place. A running program can be renamed, but not overwritten.
/// Returns true if something was swapped.
pub fn swap(target: &Path) -> std::io::Result<bool> {
    let new = staged(target);
    if !new.exists() {
        return Ok(false);
    }
    let old = target.with_extension("old.exe");
    let _ = std::fs::remove_file(&old);
    if target.exists() {
        std::fs::rename(target, &old)?;
    }
    if let Err(e) = std::fs::rename(&new, target) {
        let _ = std::fs::rename(&old, target); // put the working one back
        return Err(e);
    }
    Ok(true)
}
/// The version before the last swap, once nothing uses it any more.
pub fn tidy(target: &Path) {
    let _ = std::fs::remove_file(target.with_extension("old.exe"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("v0.2.0", "0.1.9") && newer("0.10.0", "0.9.9") && newer("1.0", "0.99.99"));
        assert!(newer("0.5.0", "0.5.0-rc.1") && newer("0.5.0-rc.2", "0.5.0-rc.1") && newer("v0.5.0-rc.1", "0.4.0") && newer("0.5.1-rc.1", "0.5.0"));
        assert!(!newer("0.5.0-rc.1", "0.5.0") && !newer("0.4.0", "0.5.0-rc.1") && !newer("0.5.0-rc.1", "0.5.0-rc.1"));
        assert!(!newer("0.2.0", "0.2.0") && !newer("v0.1.0", "0.2.0") && !newer("nonsense", "0.0.1"));
    }
    #[test]
    fn reads_a_release() {
        let json = r###"{"tag_name":"v0.3.0","draft":false,"prerelease":false,
            "body":"## 0.3.0\r\nIntro\r\n- **Portals** open folders\r\n* `search` is faster\r\nnot a list\r\n- a\n- b\n- c\n- d\n- e",
            "assets":[{"name":"duckdock.exe","url":"https://x/1","size":5,"digest":"sha256:ABC"},{"name":"other","url":"u","size":1}]}"###;
        let r = parse(json).unwrap();
        assert_eq!(r.version, "0.3.0");
        assert_eq!(r.notes.len(), NOTES);
        assert_eq!(r.notes[..2], ["Portals open folders", "search is faster"]);
        assert_eq!(r.exe, Some(Asset { url: "https://x/1".into(), size: 5, sha256: Some("abc".into()) }));
        assert!(r.plugins.is_empty()); // "other" is no program
        assert!(parse(&json.replace(r#""draft":false"#, r#""draft":true"#)).is_none());
        assert!(parse("{}").is_none() && parse("nope").is_none());
    }
    #[test]
    fn downloads_checks_and_swaps() {
        let d = std::env::temp_dir().join(format!("duckdock-update-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (target, src) = (d.join("duckdock.exe"), d.join("release.bin"));
        std::fs::write(&target, b"MZ old").unwrap();
        std::fs::write(&src, b"MZ new version").unwrap();
        let url = format!("file:///{}", src.to_string_lossy().replace('\\', "/"));
        let sha: String = Sha256::digest(b"MZ new version").iter().map(|b| format!("{b:02x}")).collect();
        // wrong size, then wrong checksum: refused, nothing left behind
        assert!(download(&Asset { url: url.clone(), size: 3, sha256: None }, &target).is_err());
        assert!(download(&Asset { url: url.clone(), size: 14, sha256: Some("00".into()) }, &target).is_err());
        assert!(!staged(&target).exists() && !swap(&target).unwrap());
        download(&Asset { url, size: 14, sha256: Some(sha) }, &target).unwrap();
        assert!(swap(&target).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"MZ new version");
        assert_eq!(std::fs::read(target.with_extension("old.exe")).unwrap(), b"MZ old");
        tidy(&target);
        assert!(!target.with_extension("old.exe").exists() && !swap(&target).unwrap());
        std::fs::remove_dir_all(d).unwrap();
    }
}

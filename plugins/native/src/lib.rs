//! What every built-in plugin needs: rows out, events in. See plugins/README.md.
use serde_json::Value;
use std::io::{BufRead, Write};
use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
use windows::core::{HSTRING, w};

/// Sends all rows. Ends the plugin when DUCKDOCK is gone.
pub fn show(rows: &[Value]) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{}", serde_json::json!({ "rows": rows })).and_then(|_| out.flush()).is_err() {
        std::process::exit(0);
    }
}
/// Calls `f` for every message from DUCKDOCK, on its own thread, and ends the plugin with DUCKDOCK.
pub fn events(f: impl Fn(Value) + Send + 'static) {
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str(&line) {
                f(v);
            }
        }
        std::process::exit(0);
    });
}
/// The id of a clicked row.
pub fn clicked(v: &Value) -> Option<&str> {
    (v["event"] == "click").then(|| v["id"].as_str()).flatten()
}
/// Opens a file, folder or program the way Explorer would.
pub fn open(what: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(what), None, None, SW_SHOWNORMAL);
    }
}
/// A label on the left, a value on the right: the usual terminal line.
pub fn line(text: &str, right: &str) -> Value {
    serde_json::json!({"text": text, "color": "muted", "fill": ".", "right": right, "right_color": "accent"})
}
pub fn head(text: &str, right: &str) -> Value {
    serde_json::json!({"text": text, "color": "muted", "fill": "-", "right": right, "right_color": "accent"})
}
/// 1 234 567
pub fn count(n: u64) -> String {
    let d = n.to_string();
    let parts: Vec<&str> = d.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).unwrap()).collect();
    parts.join(" ")
}
/// "308 GB", or "2.7 TB" from a terabyte on.
pub fn size(bytes: u64) -> String {
    let gb = bytes as f64 / (1u64 << 30) as f64;
    if gb >= 1024. { format!("{:.1} TB", gb / 1024.) } else { format!("{gb:.0} GB") }
}
/// Rounded, and never "-0".
pub fn deg(t: f64) -> String {
    let r = t.round();
    format!("{}", if r == 0. { 0. } else { r })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_read_well() {
        assert_eq!((count(0), count(1234), count(2116837)), ("0".into(), "1 234".into(), "2 116 837".into()));
        assert_eq!((size(308 << 30), size(2970 << 30)), ("308 GB".into(), "2.9 TB".into()));
        assert_eq!([-0.4, 0.4, -2.6, 9.5].map(deg), ["0", "0", "-3", "10"]);
    }
}

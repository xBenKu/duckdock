#![windows_subsystem = "windows"]
//! Clock plugin: time and date. Large digits grow with the fence.
//! A click changes the style, which is kept in style.txt.
use serde_json::{Value, json};
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetLocalTime;

const HOURS_24: bool = true;
const BLINK: bool = true; // the colon blinks every second
const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const STYLES: [&str; 6] = ["ascii", "digits", "solid", "dots", "bars", "words"];
const FILE: &str = "style.txt";

/// The time to the nearest five minutes, on two lines.
fn words(hour: u16, minute: u16) -> [String; 2] {
    const HOURS: [&str; 12] = ["TWELVE", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE", "TEN", "ELEVEN"];
    const PARTS: [&str; 7] = ["", "FIVE", "TEN", "QUARTER", "TWENTY", "TWENTY-FIVE", "HALF"];
    let name = |h: u16| HOURS[h as usize % 12];
    match (minute as usize + 2) / 5 {
        0 => [name(hour).into(), "O'CLOCK".into()],
        12 => [name(hour + 1).into(), "O'CLOCK".into()],
        n @ 1..=6 => [format!("{} PAST", PARTS[n]), name(hour).into()],
        n => [format!("{} TO", PARTS[12 - n]), name(hour + 1).into()],
    }
}

fn rows(style: &str) -> Vec<Value> {
    let t = unsafe { GetLocalTime() };
    let date = json!({"text": format!("{} {}.{:02}.{:02}", DAYS[t.wDayOfWeek as usize % 7], t.wYear, t.wMonth, t.wDay), "fill": ".", "right": format!("SEC {:02}", t.wSecond)});
    let big = |text: String, digits: &str| json!({"text": text, "big": true, "digits": digits, "color": "accent", "id": "style"});
    match style {
        "bars" => {
            let bar = |name: &str, v: u16, of: f32| json!({"text": name, "meter": v as f32 / of, "right": format!("{v:02}"), "right_color": "accent", "id": "style"});
            vec![bar("HOUR", t.wHour, 24.), bar("MIN", t.wMinute, 60.), bar("SEC", t.wSecond, 60.), date]
        }
        "words" => words(t.wHour, t.wMinute).into_iter().map(|w| big(w, "")).chain([date]).collect(),
        _ => {
            let colon = if BLINK && t.wSecond % 2 == 1 { " " } else { ":" };
            let (hour, end) = if HOURS_24 { (t.wHour, "") } else { ((t.wHour + 11) % 12 + 1, if t.wHour < 12 { " AM" } else { " PM" }) };
            vec![big(format!("{hour:02}{colon}{:02}{end}", t.wMinute), if style == "digits" { "self" } else { style }), date]
        }
    }
}

fn main() {
    let (tell, clicks) = std::sync::mpsc::channel();
    plugin::events(move |v| {
        if plugin::clicked(&v).is_some() {
            let _ = tell.send(());
        }
    });
    let saved = std::fs::read_to_string(FILE).unwrap_or_default();
    let mut style = STYLES.iter().position(|s| *s == saved.trim()).unwrap_or(0);
    loop {
        plugin::show(&rows(STYLES[style]));
        // just after the next full second
        let ms = unsafe { GetLocalTime() }.wMilliseconds.min(1000);
        if clicks.recv_timeout(Duration::from_millis(1005 - ms as u64)).is_ok() {
            style = (style + 1) % STYLES.len();
            let _ = std::fs::write(FILE, STYLES[style]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_in_words() {
        let say = |h, m| words(h, m).join(" ");
        assert_eq!(say(18, 0), "SIX O'CLOCK");
        assert_eq!(say(18, 28), "HALF PAST SIX");
        assert_eq!(say(18, 33), "TWENTY-FIVE TO SEVEN");
        assert_eq!(say(23, 58), "TWELVE O'CLOCK");
        assert_eq!(say(0, 14), "QUARTER PAST TWELVE");
        (0..24).for_each(|h| (0..60).for_each(|m| drop(words(h, m))));
        STYLES.iter().for_each(|s| assert!(rows(s).len() >= 2));
    }
}

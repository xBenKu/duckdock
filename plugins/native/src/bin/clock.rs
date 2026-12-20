#![windows_subsystem = "windows"]
//! Clock plugin: time and date. Large digits grow with the fence.
use serde_json::json;
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetLocalTime;

const HOURS_24: bool = true;
const BLINK: bool = true; // the colon blinks every second
const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

fn main() {
    plugin::events(|_| {});
    loop {
        let t = unsafe { GetLocalTime() };
        let colon = if BLINK && t.wSecond % 2 == 1 { " " } else { ":" };
        let (hour, end) = if HOURS_24 { (t.wHour, "") } else { ((t.wHour + 11) % 12 + 1, if t.wHour < 12 { " AM" } else { " PM" }) };
        plugin::show(&[
            json!({"text": format!("{hour:02}{colon}{:02}{end}", t.wMinute), "big": true, "color": "accent"}),
            json!({"text": format!("{} {}.{:02}.{:02}", DAYS[t.wDayOfWeek as usize % 7], t.wYear, t.wMonth, t.wDay), "fill": ".", "right": format!("SEC {:02}", t.wSecond)}),
        ]);
        // just after the next full second
        std::thread::sleep(Duration::from_millis(1005 - t.wMilliseconds.min(1000) as u64));
    }
}

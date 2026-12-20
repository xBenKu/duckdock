#![windows_subsystem = "windows"]
//! Disks plugin: how full every drive is. Click a drive to open it.
use plugin::size;
use serde_json::json;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
use windows::core::HSTRING;

fn main() {
    plugin::events(|v| {
        if let Some(d) = plugin::clicked(&v) {
            plugin::open(d);
        }
    });
    loop {
        let (mut rows, mut all_free, mut all_total) = (vec![], 0, 0);
        let drives = unsafe { GetLogicalDrives() };
        for i in (0..26).filter(|i| drives >> i & 1 == 1) {
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let (mut free, mut total) = (0u64, 0u64);
            // Fails quietly for empty card readers and the like.
            if unsafe { GetDiskFreeSpaceExW(&HSTRING::from(&root), None, Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
                continue;
            }
            let full = (total - free) as f64 / total as f64;
            (all_free, all_total) = (all_free + free, all_total + total);
            rows.push(json!({"text": format!("{}  {} free", &root[..2], size(free)), "color": "muted", "meter": full,
                "right": format!("{:>3.0}%", full * 100.), "right_color": if full > 0.9 { "warn" } else { "accent" }, "id": root}));
        }
        let mut all = vec![plugin::head("// DISKS", &format!("{} ONLINE", rows.len()))];
        all.append(&mut rows);
        all.push(plugin::line("$ df --total", &format!("{} / {}", size(all_free), size(all_total))));
        plugin::show(&all);
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

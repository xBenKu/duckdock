#![windows_subsystem = "windows"]
//! Telemetry plugin: processor, memory, graphics card and network, straight from Windows.
//! Click a meter to open Task Manager.
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use std::collections::{HashMap, VecDeque};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;
use windows::core::w;

const EVERY: Duration = Duration::from_secs(2);
const HEX: bool = true; // raw counter values in hex under the meters

fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    (n(idle), n(kernel) + n(user)) // kernel time includes idle time
}
fn memory() -> (f64, f64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    (gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys))
}
/// Bytes in and out over the network adapters that are real hardware.
fn network() -> (u64, u64) {
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let real = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0);
        let sum = real.fold((0, 0), |(a, b), r| (a + r.InOctets, b + r.OutOctets));
        FreeMibTable(t as *const _);
        sum
    }
}
/// The same counters as Task Manager, for any make of graphics card.
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    age: u32,
}
impl Gpu {
    fn open() -> Option<Self> {
        let (mut query, mut counter) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
        }
        Some(Self { query, counter, age: 0 })
    }
    /// The busiest 3D or compute engine. Video engines are left out: screen recording keeps them busy.
    fn load(&mut self) -> Option<f64> {
        self.age += 1;
        unsafe {
            PdhCollectQueryData(self.query);
            let (mut size, mut n) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut n, None);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut n, Some(items)) != 0 {
                return None;
            }
            let mut engines = HashMap::<String, f64>::new();
            for i in std::slice::from_raw_parts(items, n as usize) {
                let name = i.szName.to_string().unwrap_or_default().to_lowercase();
                let kind = name.rsplit_once("engtype_").map_or("", |k| k.1);
                if i.FmtValue.CStatus <= 1 && (kind.starts_with("3d") || kind.starts_with("compute")) {
                    // Each program has its own counter: add them up per engine.
                    let engine = name.split_once("_luid").map_or(name.clone(), |e| e.1.to_string());
                    *engines.entry(engine).or_default() += i.FmtValue.Anonymous.doubleValue;
                }
            }
            Some(engines.values().copied().fold(0., f64::max).min(100.))
        }
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// What DUCKDOCK costs together with its plugins, like in its settings.
#[derive(Default)]
struct Duck {
    app: u32,
    /// Processor cycles of every program at the last look.
    last: HashMap<u32, u64>,
    used: u64,
    /// Clock of the processor and cycles used by then, over half a minute.
    samples: VecDeque<(u64, u64)>,
}
impl Duck {
    fn open() -> Self {
        let mut d = Self { app: Self::parent().unwrap_or(0), ..Default::default() };
        d.look();
        d
    }
    fn parent() -> Option<u32> {
        unsafe {
            let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more && e.th32ProcessID != std::process::id() {
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
            more.then_some(e.th32ParentProcessID)
        }
    }
    /// DUCKDOCK keeps its plugins in one job. Programs opened from a fence are not in there,
    /// although Windows calls DUCKDOCK their parent too.
    fn plugins() -> Vec<u32> {
        #[repr(C)]
        struct List {
            head: [u32; 2],
            ids: [usize; 64],
        }
        let mut l = List { head: [0; 2], ids: [0; 64] };
        let ok = unsafe { QueryInformationJobObject(None, JobObjectBasicProcessIdList, &mut l as *mut _ as *mut _, size_of::<List>() as u32, None) }.is_ok();
        if ok { l.ids.iter().take(l.head[1] as usize).map(|i| *i as u32).collect() } else { vec![std::process::id()] }
    }
    /// Percent of the whole processor, and megabytes.
    fn look(&mut self) -> (f64, f64) {
        let (mut now, mut bytes) = (HashMap::new(), 0);
        for id in Self::plugins().into_iter().chain([self.app]) {
            unsafe {
                let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else { continue };
                let (mut cycles, mut m) = (0, PROCESS_MEMORY_COUNTERS_EX::default());
                let size = size_of_val(&m) as u32;
                if QueryProcessCycleTime(p, &mut cycles).is_ok() && GetProcessMemoryInfo(p, &mut m as *mut _ as *mut _, size).is_ok() {
                    now.insert(id, cycles);
                    bytes += m.PrivateUsage;
                }
                let _ = CloseHandle(p);
            }
        }
        self.used += now.iter().filter_map(|(id, c)| Some(c.saturating_sub(*self.last.get(id)?))).sum::<u64>();
        self.last = now;
        self.samples.push_back((unsafe { std::arch::x86_64::_rdtsc() }, self.used));
        if self.samples.len() > 15 {
            self.samples.pop_front();
        }
        let (a, b) = (self.samples[0], self.samples[self.samples.len() - 1]);
        let threads = std::thread::available_parallelism().map_or(1., |n| n.get() as f64);
        ((b.1 - a.1) as f64 / (b.0 - a.0).max(1) as f64 * 100. / threads, bytes as f64 / 1048576.)
    }
}

fn meter(name: &str, share: f64) -> Value {
    let share = share.clamp(0., 1.);
    json!({"text": name, "color": "muted", "meter": share, "right": format!("{:>3.0}%", share * 100.),
        "right_color": if share > 0.9 { "warn" } else { "accent" }, "id": "taskmgr"})
}
fn rate(per_second: f64) -> String {
    if per_second >= 1048576. { format!("{:.1} MB/s", per_second / 1048576.) } else { format!("{:.0} KB/s", per_second / 1024.) }
}
/// Real counters as 16-bit hex words, six to a line.
fn dump(numbers: &[u64]) -> Vec<Value> {
    let words: Vec<String> = numbers.iter().flat_map(|n| [n >> 16 & 0xffff, n & 0xffff]).map(|w| format!("{w:04X}")).collect();
    words.chunks(6).enumerate().map(|(i, c)| json!({"text": c.join(" "), "color": "muted", "fill": " ", "right": format!("+{:02X}", i * 12)})).collect()
}

fn main() {
    plugin::events(|v| {
        if plugin::clicked(&v).is_some() {
            plugin::open("taskmgr.exe");
        }
    });
    let mut duck = Duck::open();
    let mut gpu = Gpu::open();
    let (mut idle, mut total) = cpu_times();
    let (mut got, mut sent) = network();
    let mut then = Instant::now();
    loop {
        std::thread::sleep(EVERY);
        let ((i, t), (g, s), now) = (cpu_times(), network(), Instant::now());
        let cpu = 1. - (i - idle) as f64 / (t - total).max(1) as f64;
        let (used, ram) = memory();
        let dt = (now - then).as_secs_f64();
        let mut rows = vec![plugin::head("// TELEMETRY", "LIVE"), meter("CPU", cpu), meter("MEM", used / ram)];
        if let Some(load) = gpu.as_mut().and_then(Gpu::load) {
            rows.push(meter("GPU", load / 100.));
        }
        let up = unsafe { GetTickCount64() } / 60_000;
        rows.extend([
            plugin::line("NET IN", &rate(g.saturating_sub(got) as f64 / dt)),
            plugin::line("NET OUT", &rate(s.saturating_sub(sent) as f64 / dt)),
            plugin::line("RAM", &format!("{used:.1} / {ram:.0} GB")),
            plugin::line("UPTIME", &format!("{}d {:02}:{:02}", up / 1440, up / 60 % 24, up % 60)),
        ]);
        let (share, mb) = duck.look();
        rows.push(plugin::line("DUCKDOCK", &format!("{share:.2}%  {mb:.0} MB")));
        if HEX {
            rows.extend(dump(&[t, i, g, s, (used * (1u64 << 30) as f64) as u64, unsafe { GetTickCount64() }]));
        }
        plugin::show(&rows);
        (idle, total, got, sent, then) = (i, t, g, s, now);
        // The list of programs is fixed when the counter is opened, so open it again now and then.
        if gpu.as_ref().is_some_and(|g| g.age >= 5) {
            gpu = Gpu::open();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_machine() {
        let (used, ram) = memory();
        assert!(ram > 0.5 && used > 0. && used < ram);
        let (a, b) = cpu_times();
        assert!(b > a);
        assert_eq!(dump(&[0x1234_5678, 1, 2]).len(), 1);
        assert_eq!((rate(2048.), rate(3. * 1048576.)), ("2 KB/s".to_string(), "3.0 MB/s".to_string()));
        let mut d = Duck::open();
        assert!(d.app != 0 && d.look().1 > 1.);
        let _ = Gpu::open().and_then(|mut g| g.load()); // may be missing on some machines
    }
}

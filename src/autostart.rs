//! Starting with Windows.
//!
//! Windows works through its list of startup programs late and one after another: measured,
//! DUCKDOCK got its turn 44 seconds after Explorer. A task that runs at sign-in needs no
//! administrator either, and starts together with Explorer. The list stays as the way out
//! where tasks are not allowed.
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager notes what was turned off there.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

fn test() -> bool {
    std::env::var_os("DUCKDOCK_HOME").is_some()
}
fn run_name() -> PCWSTR {
    if test() { w!("DUCKDOCK test") } else { w!("DUCKDOCK") }
}
fn user() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}
/// All users of a computer share one list of tasks.
fn task_name() -> BSTR {
    if test() { "DUCKDOCK test".into() } else { format!("DUCKDOCK ({})", user()).into() }
}

/* ---------- the task ---------- */
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
fn command(exe: &str) -> String {
    format!("<Command>{}</Command>", escape(exe))
}
/// Priority 4 is the usual one. Tasks get a lower one unless told otherwise, also for the disk.
fn xml(exe: &str, user: &str) -> String {
    let (user, command) = (escape(user), command(exe));
    format!(
        r#"<Task version="1.3" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Starts DUCKDOCK when you sign in. Turn it off in the settings of DUCKDOCK.</Description></RegistrationInfo>
<Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="Author"><Exec>{command}</Exec></Actions>
</Task>"#
    )
}
fn folder() -> Result<ITaskFolder> {
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&"\\".into())
    }
}
/// Whether the task is turned on, and what it says.
fn task() -> Option<(bool, String)> {
    unsafe {
        let t = folder().ok()?.GetTask(&task_name()).ok()?;
        Some((t.Enabled().ok()?.as_bool(), String::from_utf16_lossy(&t.Xml().ok()?)))
    }
}
fn add_task(exe: &str) -> Result<()> {
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), user());
    let none = VARIANT::default();
    unsafe {
        folder()?.RegisterTask(&task_name(), &xml(exe, &user).into(), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none)?;
    }
    Ok(())
}

/* ---------- the list ---------- */
fn listed() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, run_name(), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}
fn turned_off_in_task_manager() -> bool {
    let (mut v, mut n) = ([0u8; 32], 32u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, APPROVED, run_name(), RRF_RT_REG_BINARY, None, Some(v.as_mut_ptr() as *mut c_void), Some(&mut n)) };
    r == ERROR_SUCCESS && n > 0 && v[0] & 1 == 1
}
fn list(exe: Option<&str>) {
    let r = unsafe {
        match exe {
            Some(e) => {
                let v: Vec<u16> = format!("\"{e}\"\0").encode_utf16().collect();
                RegSetKeyValueW(HKEY_CURRENT_USER, RUN, run_name(), REG_SZ.0, Some(v.as_ptr() as *const c_void), v.len() as u32 * 2)
            }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, run_name()),
        }
    };
    if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
        eprintln!("could not change autostart: {r:?}");
    }
}

/* ---------- for the app ---------- */
/// Asking Windows takes a few milliseconds, too long for every picture of the settings.
static KNOWN: AtomicU8 = AtomicU8::new(UNKNOWN);
const UNKNOWN: u8 = 2;

pub fn on() -> bool {
    if KNOWN.load(Relaxed) == UNKNOWN {
        KNOWN.store((task().is_some_and(|t| t.0) || listed() && !turned_off_in_task_manager()) as u8, Relaxed);
    }
    KNOWN.load(Relaxed) == 1
}
/// Look again next time: it can be changed outside DUCKDOCK too.
pub fn forget() {
    KNOWN.store(UNKNOWN, Relaxed);
}
pub fn set(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.display().to_string();
    if !on {
        list(None);
        if task().is_some()
            && let Err(e) = folder().and_then(|f| unsafe { f.DeleteTask(&task_name(), 0) })
        {
            eprintln!("could not remove the startup task: {e}");
        }
    } else if let Err(e) = add_task(&exe) {
        eprintln!("no startup task, using the list: {e}");
        list(Some(&exe));
    } else {
        list(None); // never both: a second start opens the settings
    }
    forget();
}

/// On the first start, start with Windows from now on. Later, follow the program if its folder
/// was moved, and move on from the list that older versions used.
pub fn keep(first: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    // A copy opened straight from a ZIP will be gone tomorrow. Test builds leave the real entry alone.
    if !test() && (cfg!(debug_assertions) || exe.starts_with(std::env::temp_dir())) {
        return;
    }
    if first {
        return set(true);
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        match task() {
            // Turned off in Windows: leave it.
            Some((false, _)) => {}
            Some((true, xml)) if xml.contains(&command(&exe.display().to_string())) => {
                if listed() {
                    list(None);
                }
            }
            Some(_) => set(true),
            None if listed() && !turned_off_in_task_manager() => set(true),
            None => {}
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn task_text() {
        let x = super::xml("C:\\Tom & Jerry\\duckdock.exe", "PC\\a<b");
        assert!(x.contains("<Command>C:\\Tom &amp; Jerry\\duckdock.exe</Command>") && x.contains("<UserId>PC\\a&lt;b</UserId>"));
        assert!(x.contains(&super::command("C:\\Tom & Jerry\\duckdock.exe")) && !x.contains(&super::command("C:\\duckdock.exe")));
    }
}

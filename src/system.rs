use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Shell::{IsUserAnAdmin, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, w},
};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "YTaskbar";

fn command() -> std::io::Result<String> {
    Ok(format!(
        r#""{}" --silent"#,
        std::env::current_exe()?.display()
    ))
}
pub fn startup() -> bool {
    let Ok(command) = command() else { return false };
    CURRENT_USER
        .open(RUN)
        .and_then(|k| k.get_string(NAME))
        .is_ok_and(|v| v == command)
}
pub fn toggle_startup() -> Result<bool, Box<dyn std::error::Error>> {
    let key = CURRENT_USER.create(RUN)?;
    if startup() {
        key.remove_value(NAME)?;
        Ok(false)
    } else {
        key.set_string(NAME, command()?)?;
        Ok(true)
    }
}
pub fn admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}
pub fn elevate(owner: usize) -> bool {
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let exe = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(
            Some(HWND(owner as _)),
            w!("runas"),
            &exe,
            w!("--elevated"),
            None,
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}
pub fn wait_for_host() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    for _ in 0..60 {
        unsafe {
            let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) else {
                break;
            };
            if FindWindowExW(Some(bar), None, w!("YTaskbar.Test"), None).is_err() {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

// Upgrade only an existing entry for this executable. Never opt a user in.
pub fn migrate_startup() {
    let Ok(cmd) = command() else { return };
    let Ok(key) = CURRENT_USER.open(RUN) else {
        return;
    };
    if key
        .get_string(NAME)
        .is_ok_and(|v| Some(v.as_str()) == cmd.strip_suffix(" --silent"))
    {
        let _ = CURRENT_USER
            .create(RUN)
            .and_then(|k| k.set_string(NAME, cmd));
    }
}

pub fn disable_startup() -> Result<(), Box<dyn std::error::Error>> {
    if startup() {
        CURRENT_USER.create(RUN)?.remove_value(NAME)?;
    }
    Ok(())
}

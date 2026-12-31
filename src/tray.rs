use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::{
    Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const EVENT: u32 = WM_APP + 163;
static EXIT: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);

pub fn activate_existing(silent: bool) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(w!("Zed::Window"), w!("Y Taskbar")) else {
            return false;
        };
        if !silent {
            let _ = ShowWindowAsync(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
        true
    }
}

fn brand_icon(size: i32) -> Option<HICON> {
    unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let image = LoadImageW(
            Some(instance.into()),
            windows::core::PCWSTR(1usize as _),
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        )
        .ok()?;
        Some(HICON(image.0))
    }
}
fn notify(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: EVENT,
            ..Default::default()
        };
        for (dst, ch) in data.szTip.iter_mut().zip("Y Taskbar".encode_utf16()) {
            *dst = ch;
        }
        if action == NIM_DELETE {
            return Shell_NotifyIconW(action, &data).as_bool();
        }
        let Some(icon) = brand_icon(32) else {
            return false;
        };
        data.hIcon = icon;
        Shell_NotifyIconW(action, &data).as_bool()
    }
}

fn install(hwnd: HWND) {
    let ok = notify(hwnd, NIM_ADD) || notify(hwnd, NIM_MODIFY);
    READY.store(ok, Ordering::Relaxed);
    unsafe {
        if ok {
            let _ = KillTimer(Some(hwnd), EVENT as usize);
        } else {
            SetTimer(Some(hwnd), EVENT as usize, 2000, None);
        }
    }
}

unsafe extern "system" fn handler(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    recreated: usize,
) -> LRESULT {
    unsafe {
        if msg as usize == recreated || (msg == WM_TIMER && wp.0 == EVENT as usize) {
            install(hwnd);
            return LRESULT(0);
        }
        match msg {
            EVENT => {
                match lp.0 as u32 {
                    WM_LBUTTONDBLCLK => {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = SetForegroundWindow(hwnd);
                    }
                    WM_RBUTTONUP => {
                        let mut p = POINT::default();
                        if let Ok(menu) = CreatePopupMenu() {
                            let _ = AppendMenuW(menu, MF_STRING, 1, w!("打开设置"));
                            let _ = AppendMenuW(menu, MF_STRING, 2, w!("退出"));
                            let _ = GetCursorPos(&mut p);
                            let _ = SetForegroundWindow(hwnd);
                            let choice = TrackPopupMenu(
                                menu,
                                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                                p.x,
                                p.y,
                                None,
                                hwnd,
                                None,
                            )
                            .0;
                            let _ = DestroyMenu(menu);
                            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                            if choice == 1 {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                                let _ = SetForegroundWindow(hwnd);
                            }
                            if choice == 2 {
                                EXIT.store(true, Ordering::Relaxed);
                                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_CLOSE if READY.load(Ordering::Relaxed) && !EXIT.load(Ordering::Relaxed) => {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return LRESULT(0);
            }
            WM_DESTROY => {
                notify(hwnd, NIM_DELETE);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

pub struct Tray(HWND);
impl Tray {
    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.0).as_bool() && !IsIconic(self.0).as_bool() }
    }
    pub fn attach(window: &gpui_kit::Window, width: i32, height: i32) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        unsafe {
            // The GPUI Windows backend defers placement for initially hidden windows.
            if !IsWindowVisible(hwnd).as_bool() {
                let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) as i32;
                let mut area = RECT::default();
                if dpi > 0
                    && SystemParametersInfoW(
                        SPI_GETWORKAREA,
                        0,
                        Some((&raw mut area).cast()),
                        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                    )
                    .is_ok()
                {
                    let (mut outer, mut client) = (RECT::default(), RECT::default());
                    let _ = GetWindowRect(hwnd, &mut outer);
                    let _ = GetClientRect(hwnd, &mut client);
                    let frame_w = (outer.right - outer.left - client.right).max(0);
                    let frame_h = (outer.bottom - outer.top - client.bottom).max(0);
                    let w = (width * dpi / 96 + frame_w).min(area.right - area.left);
                    let h = (height * dpi / 96 + frame_h).min(area.bottom - area.top);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        (area.left + area.right - w) / 2,
                        (area.top + area.bottom - h) / 2,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
            }
            for (kind, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
                if let Some(icon) = brand_icon(size) {
                    SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(icon.0 as isize)),
                    );
                }
            }
            let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
            if msg == 0 || !SetWindowSubclass(hwnd, Some(handler), 1, msg as usize).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_SHOW);
                return None;
            }
        }
        install(hwnd);
        Some(Self(hwnd))
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        notify(self.0, NIM_DELETE);
        unsafe {
            let _ = RemoveWindowSubclass(self.0, Some(handler), 1);
        }
    }
}

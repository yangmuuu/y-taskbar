use crate::settings::Settings;
use crate::{metrics, modern, render};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::ScreenToClient,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::*,
        },
    },
    core::{Interface, PCWSTR, w},
};

use std::io::{BufRead, Write};
use std::process::{ChildStdin, Command, Stdio};

#[derive(Default)]
pub struct Control {
    pub status: String,
    pub items: Vec<metrics::Item>,
    pipe: Option<ChildStdin>,
}

impl Control {
    pub fn set(&mut self, value: &Settings) {
        if let Some(pipe) = &mut self.pipe {
            let _ = writeln!(pipe, "{}", serde_json::to_string(value).unwrap());
        }
    }
}

// Keeping the Explorer changes in a helper lets it restore the strip even
// when the GPUI process terminates without running destructors.
pub fn start() -> Arc<Mutex<Control>> {
    let shared = Arc::new(Mutex::new(Control::default()));
    let weak = Arc::downgrade(&shared);
    let child = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg("--taskbar-host")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
    });
    match child {
        Ok(mut child) => {
            shared.lock().unwrap().pipe = child.stdin.take();
            thread::spawn(move || {
                let reader = std::io::BufReader::new(child.stdout.take().unwrap());
                for line in reader.lines().map_while(Result::ok) {
                    let Some(s) = weak.upgrade() else { break };
                    if let Ok((status, items)) =
                        serde_json::from_str::<(String, Vec<metrics::Item>)>(&line)
                    {
                        let mut c = s.lock().unwrap();
                        c.status = status;
                        c.items = items;
                    }
                }
                let _ = child.wait();
                if let Some(s) = weak.upgrade() {
                    s.lock().unwrap().status = "任务栏进程已退出".into();
                }
            });
        }
        Err(e) => shared.lock().unwrap().status = e.to_string(),
    }
    shared
}

pub fn host() {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Settings>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    unsafe {
        let _ = run(rx);
    }
}

struct Reservation {
    strip: HWND,
    parent: HWND,
    original_left: i32,
    applied_left: i32,
}

fn move_left(strip: HWND, parent: HWND, left: i32) -> Option<()> {
    unsafe {
        let r = rect(strip)?;
        let mut p = POINT { x: left, y: r.top };
        ScreenToClient(parent, &mut p).ok().ok()?;
        SetWindowPos(
            strip,
            None,
            p.x,
            p.y,
            r.right - left,
            r.bottom - r.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .ok()
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        // Only undo our own shift. Explorer may have already reset the band.
        if unsafe { GetParent(self.strip) }.ok() == Some(self.parent)
            && rect(self.strip).is_some_and(|r| r.left == self.applied_left)
        {
            let _ = move_left(self.strip, self.parent, self.original_left);
        }
    }
}

fn reserve(
    items: &[metrics::Item],
    slot: &mut Option<Reservation>,
    offset: i32,
    peak: &mut i32,
) -> Option<(HWND, RECT)> {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let parent = FindWindowExW(Some(bar), None, w!("ReBarWindow32"), None).ok()?;
        let strip = FindWindowExW(Some(parent), None, w!("MSTaskSwWClass"), None).ok()?;
        let list = FindWindowExW(Some(strip), None, w!("MSTaskListWClass"), None).ok()?;
        let start = rect(FindWindowExW(Some(bar), None, w!("Start"), None).ok()?)?;
        let r = rect(strip)?;
        let dpi = GetDpiForWindow(bar) as i32;
        let scale = |v: i32| (v * dpi + 48) / 96;
        if dpi == 0 || r.bottom - r.top < scale(16) || r.right - r.left <= r.bottom - r.top {
            return None;
        }
        if slot
            .as_ref()
            .is_some_and(|s| s.strip != strip || s.parent != parent || s.applied_left != r.left)
        {
            *slot = None;
        }
        let origin = slot.as_ref().map_or(r.left, |s| s.original_left);
        let left = origin + scale(6 + offset);
        let dips = metrics::widths(items).find(|&d| left + scale(d + 6) + scale(200) <= r.right)?;
        // Keep Explorer buttons stable when the number of digits changes.
        if left + scale(*peak + 6) + scale(200) > r.right {
            *peak = 0;
        }
        *peak = (*peak).max(dips);
        let target = left + scale(*peak + 6);
        if origin < start.right {
            return None;
        }
        if r.left != target {
            move_left(strip, parent, target)?;
            let s = slot.get_or_insert(Reservation {
                strip,
                parent,
                original_left: origin,
                applied_left: target,
            });
            s.applied_left = target;
            // Explorer may update its nested task list after SetWindowPos returns.
            for _ in 0..10 {
                if rect(strip)?.left == target && rect(list)?.left >= target {
                    break;
                }
                thread::sleep(Duration::from_millis(8));
            }
        }
        if rect(strip)?.left != target || rect(list)?.left < target {
            return None;
        }
        let height = r.bottom - r.top;
        let mut p = POINT {
            x: left,
            y: (r.top + r.bottom - height) / 2,
        };
        ScreenToClient(bar, &mut p).ok().ok()?;
        Some((
            bar,
            RECT {
                left: p.x,
                top: p.y,
                right: p.x + scale(dips),
                bottom: p.y + height,
            },
        ))
    }
}
fn place(left: i32, right: i32, dpi: i32, dips: i32) -> Option<(i32, i32)> {
    let pad = (6 * dpi + 48) / 96;
    let width = (dips * dpi + 48) / 96;
    let x = right - pad - width;
    (x >= left + pad).then_some((x, width))
}
fn rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r).ok()?;
    }
    Some(r)
}

// Classic Explorer exposes individual task buttons through MSAA, including
// zero-sized placeholders. Reserve every non-empty item, even the trailing grip.
fn locate(items: &[metrics::Item]) -> Option<(HWND, RECT)> {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let child = |parent, class: PCWSTR| FindWindowExW(Some(parent), None, class, None).ok();
        let rebar = child(bar, w!("ReBarWindow32"))?;
        let list = child(child(rebar, w!("MSTaskSwWClass"))?, w!("MSTaskListWClass"))?;
        let bounds = rect(list)?;
        let tray = rect(child(bar, w!("TrayNotifyWnd"))?)?;
        let start = rect(child(bar, w!("Start"))?)?;
        let dpi = GetDpiForWindow(bar) as i32;
        if dpi == 0 || bounds.right - bounds.left <= bounds.bottom - bounds.top {
            return None;
        }
        let mut raw = std::ptr::null_mut();
        AccessibleObjectFromWindow(list, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw)
            .ok()?;
        if raw.is_null() {
            return None;
        }
        let acc = IAccessible::from_raw(raw);
        let n = acc.accChildCount().ok()?;
        if !(1..=512).contains(&n) {
            return None;
        }
        let mut end = None;
        for i in 1..=n {
            let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
            acc.accLocation(&mut x, &mut y, &mut w, &mut h, &i.into())
                .ok()?;
            if w == 0 && h == 0 {
                continue;
            }
            if w <= 0 || h <= 0 || y >= bounds.bottom || y + h <= bounds.top {
                return None;
            }
            end = Some(end.unwrap_or(bounds.left).max(x + w));
        }
        if acc.accChildCount().ok()? != n || rect(list)? != bounds {
            return None;
        }
        let (x, width) = metrics::widths(items).find_map(|dips| {
            place(
                end?.max(start.right),
                bounds.right.min(tray.left),
                dpi,
                dips,
            )
        })?;
        let height = bounds.bottom - bounds.top;
        if height < 4 {
            return None;
        }
        let mut p = POINT {
            x,
            y: (bounds.top + bounds.bottom - height) / 2,
        };
        ScreenToClient(bar, &mut p).ok().ok()?;
        Some((
            bar,
            RECT {
                left: p.x,
                top: p.y,
                right: p.x + width,
                bottom: p.y + height,
            },
        ))
    }
}

unsafe fn run(rx: std::sync::mpsc::Receiver<Settings>) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("YTaskbar.Test");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class,

            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let mut mounted: Option<(HWND, HWND, RECT)> = None;
        if let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) {
            if FindWindowExW(Some(bar), None, class, None).is_ok() {
                return Ok(());
            }
        }
        let mut slot = None;
        let mut settings = Settings::load();
        let mut last = String::new();
        let mut peak = 0;
        let mut cache: Option<((Vec<String>, i32, i32), Vec<i32>)> = None;
        let feed = metrics::Feed::start(&settings);
        let mut modern = modern::Modern::new();
        let mut painted = None;
        loop {
            match rx.try_recv() {
                Ok(v) => {
                    let v = rx.try_iter().last().unwrap_or(v);
                    feed.configure(&v, Some(&settings));
                    settings = v;
                    peak = 0;
                    cache = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                _ => {}
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }

            let offset = settings.offset;
            let mut items = feed.items(&settings);

            let shell = FindWindowW(w!("Shell_TrayWnd"), None).ok();
            if let Some(bar) = shell {
                let dpi = (GetDpiForWindow(bar) as i32).max(1);
                let height = rect(bar).map_or(30, |r| r.bottom - r.top);
                // Numeric samples update the text only. Configuration changes
                // invalidate this cache in the command handler above.
                let dynamic: Vec<_> = items
                    .iter()
                    .zip(settings.columns.iter().filter(|c| c.enabled))
                    .filter(|(_, c)| c.width == 0 && c.kind == crate::settings::Kind::Text)
                    .map(|(item, _)| item.text.clone())
                    .collect();
                let input = (dynamic, dpi, height);
                if let Some((_, widths)) = cache.as_ref().filter(|(prev, _)| *prev == input) {
                    for (item, width) in items.iter_mut().zip(widths) {
                        item.width = *width;
                    }
                } else {
                    render::fit(&mut items, &settings, dpi, height);
                    cache = Some((
                        input,
                        items.iter().map(|item| item.width).collect::<Vec<i32>>(),
                    ));
                }
            }
            let native = shell.filter(|bar| {
                FindWindowExW(
                    Some(*bar),
                    None,
                    w!("Windows.UI.Composition.DesktopWindowContentBridge"),
                    None,
                )
                .is_ok()
                    || FindWindowExW(Some(*bar), None, w!("ReBarWindow32"), None).is_err()
            });
            let next = if items.is_empty() {
                slot = None;
                None
            } else if let Some(bar) = native {
                slot = None;
                modern.locate(bar, offset, &items)
            } else if offset == -1 {
                slot = None;
                locate(&items)
            } else {
                let pos = reserve(&items, &mut slot, offset, &mut peak);
                if pos.is_none() {
                    slot = None;
                }
                pos
            };
            if let Some((window, parent, _)) = mounted {
                if !IsWindow(Some(window)).as_bool() || GetParent(window).ok() != Some(parent) {
                    mounted = None;
                } else if next.map(|v| v.0) != Some(parent) {
                    DestroyWindow(window)?;
                    mounted = None;
                }
            }
            let status = if let Some((bar, r)) = next {
                let width = r.right - r.left;
                let height = r.bottom - r.top;
                let hwnd = match mounted {
                    Some((hwnd, _, _)) => hwnd,
                    None => {
                        let hwnd = CreateWindowExW(
                            WS_EX_LAYERED
                                | WS_EX_TRANSPARENT
                                | WS_EX_NOACTIVATE
                                | WS_EX_NOPARENTNOTIFY,
                            class,
                            w!("Y Taskbar"),
                            WS_CHILD,
                            r.left,
                            r.top,
                            width,
                            height,
                            Some(bar),
                            None,
                            Some(instance),
                            None,
                        )?;

                        hwnd
                    }
                };
                let dpi = GetDpiForWindow(bar) as i32;
                let key = (items.clone(), dpi, render::light_theme(), settings.clone());
                let changed = mounted.map(|m| m.2) != Some(r);
                if changed || painted.as_ref() != Some(&key) {
                    render::draw(
                        hwnd,
                        SIZE {
                            cx: width,
                            cy: height,
                        },
                        dpi,
                        &items,
                        key.2,
                        &settings,
                    )?;
                    painted = Some(key);
                }
                if changed {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOP),
                        r.left,
                        r.top,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )?;
                    mounted = Some((hwnd, bar, r));
                }
                format!("已挂载 · 左距 {} px · {} × {} px", r.left, width, height)
            } else {
                if items.is_empty() {
                    "所有指标已关闭".into()
                } else {
                    "已隐藏 · 空位不足或布局无法识别".into()
                }
            };
            let status = serde_json::to_string(&(status, items)).unwrap();
            if status != last {
                if writeln!(std::io::stdout(), "{}", status).is_err() {
                    break;
                }
                last = status;
            }

            thread::sleep(Duration::from_millis(250));
        }
        if let Some((hwnd, _, _)) = mounted {
            let _ = DestroyWindow(hwnd);
        }
        CoUninitialize();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_in_gap() {
        assert_eq!(place(100, 500, 96, 370), Some((124, 370)));
        assert_eq!(place(100, 480, 96, 370), None);
    }
}
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

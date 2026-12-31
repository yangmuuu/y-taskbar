use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::ScreenToClient,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{Accessibility::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::w,
};

// Use only gaps outside the entire button cluster. Never resize XAML controls.
fn gap(
    start: i32,
    end: i32,
    widgets: i32,
    tray: i32,
    width: i32,
    pad: i32,
    offset: i32,
) -> Option<i32> {
    let left = widgets + pad;
    let before = start - pad - width;
    let after = end + pad;
    let right = tray - pad - width;
    if offset >= 0 && before >= left {
        return Some((before - offset).max(left));
    }
    if right >= after {
        return Some(if offset < 0 {
            right
        } else {
            (after + offset).min(right)
        });
    }
    (before >= left).then_some(before)
}

pub struct Modern(Option<IUIAutomation>);
impl Modern {
    pub fn new() -> Self {
        Self(None)
    }
    pub fn locate(
        &mut self,
        bar: HWND,
        offset: i32,
        items: &[crate::metrics::Item],
    ) -> Option<(HWND, RECT)> {
        unsafe {
            if self.0.is_none() {
                self.0 = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
            }
            let api = self.0.as_ref()?;
            let mut bounds = RECT::default();
            GetWindowRect(bar, &mut bounds).ok()?;
            if bounds.right - bounds.left <= bounds.bottom - bounds.top {
                return None;
            }
            let tray = FindWindowExW(Some(bar), None, w!("TrayNotifyWnd"), None).ok()?;
            let mut tr = RECT::default();
            GetWindowRect(tray, &mut tr).ok()?;
            let root = api.ElementFromHandle(bar).ok()?;
            let elements = root
                .FindAll(TreeScope_Descendants, &api.CreateTrueCondition().ok()?)
                .ok()?;
            let mut buttons = Vec::new();
            let mut start = None;
            for i in 0..elements.Length().ok()? {
                let e = elements.GetElement(i).ok()?;
                if e.CurrentIsOffscreen().ok()?.as_bool() {
                    continue;
                }
                let r = e.CurrentBoundingRectangle().ok()?;
                if r.left >= tr.left
                    || r.right <= r.left
                    || r.bottom <= bounds.top
                    || r.top >= bounds.bottom
                {
                    continue;
                }
                let id = e.CurrentAutomationId().ok()?.to_string();
                let class = e.CurrentClassName().ok()?.to_string();
                if id == "StartButton" || class == "StartButton" {
                    start = Some(r.left);
                }
                let kind = e.CurrentControlType().ok()?;
                if kind == UIA_ButtonControlTypeId
                    || kind == UIA_ListItemControlTypeId
                    || kind == UIA_MenuItemControlTypeId
                    || kind == UIA_EditControlTypeId
                    || class.contains("TaskListButton")
                    || id.contains("Widgets")
                {
                    buttons.push((r.left, r.right));
                }
            }
            let start = start?;
            let mut widgets = bounds.left;
            let mut end = start;
            for (l, r) in buttons {
                if l < start {
                    widgets = widgets.max(r);
                } else {
                    end = end.max(r);
                }
            }
            if end <= start || tr.left > bounds.right {
                return None;
            }
            let dpi = GetDpiForWindow(bar) as i32;
            if dpi <= 0 {
                return None;
            }
            let scale = |v: i32| (v * dpi + 48) / 96;
            let (x, width) = crate::metrics::widths(items).find_map(|dips| {
                let width = scale(dips);
                let x = gap(
                    start,
                    end,
                    widgets,
                    tr.left,
                    width,
                    scale(8),
                    if offset < 0 { -1 } else { scale(offset) },
                )?;
                Some((x, width))
            })?;
            let h = bounds.bottom - bounds.top;
            let mut p = POINT {
                x,
                y: (bounds.top + bounds.bottom - h) / 2,
            };
            ScreenToClient(bar, &mut p).ok().ok()?;
            Some((
                bar,
                RECT {
                    left: p.x,
                    top: p.y,
                    right: p.x + width,
                    bottom: p.y + h,
                },
            ))
        }
    }
}
#[test]
fn respects_widgets_and_tray() {
    assert_eq!(gap(600, 1000, 120, 1700, 370, 8, 0), Some(222));
    assert_eq!(gap(0, 1000, 0, 1700, 370, 8, 0), Some(1008));
    assert_eq!(gap(0, 1000, 0, 1700, 370, 8, -1), Some(1322));
    assert_eq!(gap(300, 1500, 120, 1700, 370, 8, 0), None);
}

use windows::{
    Win32::{
        Foundation::RECT,
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{FindWindowW, GetWindowRect},
        },
    },
    core::w,
};

pub struct Taskbar {
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
}

impl Taskbar {
    pub fn detect() -> Option<Self> {
        let mut rect = RECT::default();
        // Explorer owns the handle and can recreate it between calls.
        let dpi = unsafe {
            let hwnd = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
            GetWindowRect(hwnd, &mut rect).ok()?;
            GetDpiForWindow(hwnd)
        };
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        (width > 0 && height > 0 && dpi > 0).then_some(Self { width, height, dpi })
    }

    pub fn scale_percent(&self) -> u32 {
        (self.dpi * 100 + 48) / 96
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_windows_scales() {
        for (dpi, percent) in [(96, 100), (120, 125), (144, 150), (192, 200)] {
            assert_eq!(
                Taskbar {
                    width: 1920,
                    height: 48,
                    dpi
                }
                .scale_percent(),
                percent
            );
        }
    }
}

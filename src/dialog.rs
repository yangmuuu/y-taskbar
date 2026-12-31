use crate::settings::Settings;
use windows::Win32::{
    Foundation::{COLORREF, HWND},
    Graphics::Gdi::LOGFONTW,
    UI::{Controls::Dialogs::*, HiDpi::GetDpiForWindow},
};

fn swap(value: u32) -> u32 {
    value.swap_bytes() >> 8
}
pub fn color(owner: HWND, current: u32) -> Option<u32> {
    let mut custom = [COLORREF(0xffffff); 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        lpCustColors: custom.as_mut_ptr(),
        rgbResult: COLORREF(swap(current)),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    unsafe {
        ChooseColorW(&mut dialog)
            .as_bool()
            .then(|| swap(dialog.rgbResult.0))
    }
}
pub fn font(owner: HWND, s: &Settings) -> Option<(String, i32, bool)> {
    let dpi = unsafe { GetDpiForWindow(owner) } as i32;
    let mut f = LOGFONTW {
        lfHeight: -(s.size * dpi + 48) / 96,
        lfWeight: if s.bold { 600 } else { 400 },
        ..Default::default()
    };
    for (dst, c) in f.lfFaceName[..31].iter_mut().zip(s.font.encode_utf16()) {
        *dst = c;
    }
    let mut d = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut f,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOVERTFONTS,
        ..Default::default()
    };
    if !unsafe { ChooseFontW(&mut d) }.as_bool() {
        return None;
    }
    let n = f.lfFaceName.iter().position(|c| *c == 0).unwrap_or(32);
    Some((
        String::from_utf16_lossy(&f.lfFaceName[..n]),
        ((d.iPointSize * 2 + 7) / 15).clamp(8, 32),
        f.lfWeight >= 550,
    ))
}

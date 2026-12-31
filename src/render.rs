use crate::metrics::Item;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        System::Registry::*,
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::w,
};

pub fn light_theme() -> bool {
    let mut value = 0u32;
    let mut size = 4;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
        .is_ok()
            && value == 1
    }
}

// Draw white glyphs on black for coverage, then premultiply into BGRA.
fn tint(alpha: u32, color: u32) -> u32 {
    let channel = |shift: u32| (((color >> shift) & 255) * alpha + 127) / 255;
    (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

// Preserve a readable line even when stored margins exceed a shorter taskbar.
fn vertical(height: i32, requested: i32, top: i32, bottom: i32) -> (i32, i32, i32) {
    let h = height.max(1);
    let font = requested.min((h * 4 / 5).max(1));
    let room = (h - (font * 5 + 3) / 4).max(0);
    let total = top + bottom;
    if total > room {
        let used_top = top * room / total;
        (used_top, h - (room - used_top), font)
    } else {
        (top, h - bottom, font)
    }
}

#[test]
fn excessive_margins_preserve_text() {
    assert_eq!(vertical(30, 14, 24, 24), (6, 24, 14));
    assert_eq!(vertical(30, 14, 2, 5), (2, 25, 14));
    assert_eq!(vertical(30, 32, 0, 0), (0, 30, 24));
}

pub fn draw(
    hwnd: HWND,
    size: SIZE,
    dpi: i32,
    items: &[Item],
    light: bool,
    settings: &crate::settings::Settings,
) -> windows::core::Result<()> {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let dc = CreateCompatibleDC(None);
        let scale = |v: i32| (v * dpi + 48) / 96;

        let (top, bottom, font_height) = vertical(
            size.cy,
            scale(settings.size),
            scale(settings.top),
            scale(settings.bottom),
        );

        let font = make_font(settings, font_height);
        let old_bmp = SelectObject(dc, bitmap.into());
        let old_font = SelectObject(dc, font.into());
        SetTextColor(dc, COLORREF(0xffffff));
        SetBkMode(dc, TRANSPARENT);
        let len = (size.cx * size.cy) as usize;
        std::ptr::write_bytes(bits.cast::<u32>(), 0, len);
        let mut x = 0;
        let mut spans = Vec::new();
        let mut emoji_cells = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let left = scale(x);
            x += item.width;
            let right = scale(x);
            if right > size.cx {
                break;
            }
            let mut r = RECT {
                left,
                top,
                right: if index + 1 < items.len() {
                    right - scale(settings.gap)
                } else {
                    right
                },
                bottom,
            };
            if crate::emoji::contains(&item.text) {
                emoji_cells.push((r, item));
            }
            let mut text: Vec<_> = item.text.encode_utf16().collect();
            DrawTextW(
                dc,
                &mut text,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            spans.push((
                left as usize..right as usize,
                if light { item.light } else { item.dark },
            ));
        }
        let _ = GdiFlush();
        for row in
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), len).chunks_mut(size.cx as usize)
        {
            for (range, color) in &spans {
                for pixel in &mut row[range.clone()] {
                    *pixel = tint(*pixel & 255, *color);
                }
            }
        }
        // Retain the monochrome GDI fallback if the color path is unavailable.
        for (r, item) in emoji_cells {
            let _ = crate::emoji::paint(
                dc,
                r,
                &item.text,
                settings,
                font_height,
                if light { item.light } else { item.dark },
            );
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            BlendFlags: 0,
        };
        let result = UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&size),
            Some(dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(dc, old_font);
        SelectObject(dc, old_bmp);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result
    }
}

#[test]
fn premultiply() {
    assert_eq!(tint(0, 0xffffff), 0);
    assert_eq!(tint(128, 0xff0000), 0x80800000);
}

fn make_font(settings: &crate::settings::Settings, font_height: i32) -> HFONT {
    let face = windows::core::HSTRING::from(&settings.font);
    unsafe {
        CreateFontW(
            -font_height,
            0,
            0,
            0,
            if settings.bold { 600 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            windows::core::PCWSTR(face.as_ptr()),
        )
    }
}

pub fn fit(items: &mut [Item], settings: &crate::settings::Settings, dpi: i32, height: i32) {
    if items.is_empty() {
        return;
    }
    let scale = |v: i32| (v * dpi + 48) / 96;
    let (top, bottom, h) = vertical(
        height,
        scale(settings.size),
        scale(settings.top),
        scale(settings.bottom),
    );
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = make_font(settings, h);
        let old = SelectObject(dc, font.into());
        let count = items.len();
        for (i, (item, c)) in items
            .iter_mut()
            .zip(settings.columns.iter().filter(|c| c.enabled))
            .enumerate()
        {
            if c.width != 0 {
                continue;
            }
            let measure = |text: &str| -> i32 {
                if crate::emoji::contains(text) {
                    if let Ok(px) = crate::emoji::measure(text, settings, h, bottom - top) {
                        return px;
                    }
                }
                let utf16: Vec<_> = text.encode_utf16().collect();
                let mut size = SIZE::default();
                if GetTextExtentPoint32W(dc, &utf16, &mut size).as_bool() {
                    size.cx
                } else {
                    scale(80)
                }
            };
            let pixels = if c.kind == crate::settings::Kind::Text {
                measure(&item.text)
            } else {
                // Proportional fonts may have a narrow "1". Probe the widest
                // digit, retaining the label, decimal separator and unit.
                let widest = ('0'..='9').max_by_key(|d| measure(&d.to_string())).unwrap();
                let prefix = c.with_label("").len();
                c.width_samples()
                    .iter()
                    .map(|sample| {
                        let (label, value) = sample.split_at(prefix);
                        let wide = value.replace(|c: char| c.is_ascii_digit(), &widest.to_string());
                        measure(sample).max(measure(&format!("{label}{wide}")))
                    })
                    .max()
                    .unwrap_or(0)
            };
            let width = ((pixels * 96 + dpi - 1) / dpi + 2).clamp(2, 600);
            item.width = width + if i + 1 < count { settings.gap } else { 0 };
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
    }
}

#[test]
fn numeric_columns_stay_put() {
    use crate::settings::Settings;
    let mut s = Settings::default();
    s.columns[0].label = "🟢".into();
    s.columns[1].format.memory = 2;
    s.columns[3].width = 85;
    for dpi in [96, 120, 144, 192] {
        let mut previous = None;
        for values in [
            ["—", "—", "—", "—"],
            ["1%", "9.9 G", "1 B/s", "1 B/s"],
            ["100%", "10.0 G", "1023 KB/s", "1.0 MB/s"],
            ["9%", "8.0 G", "1.0 GB/s", "0 B/s"],
        ] {
            let mut items: Vec<_> = s
                .columns
                .iter()
                .zip(values)
                .map(|(c, v)| Item::new(c.with_label(v), c.width, 0, 0))
                .collect();
            fit(&mut items, &s, dpi, 30 * dpi / 96);
            let widths: Vec<_> = items.iter().map(|i| i.width).collect();
            assert_eq!(widths[3], 85);
            if let Some(old) = previous {
                assert_eq!(widths, old);
            }
            previous = Some(widths);
        }
    }
}

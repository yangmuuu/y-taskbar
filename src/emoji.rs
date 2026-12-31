use crate::settings::Settings;
use unicode_segmentation::UnicodeSegmentation;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
    core::{HSTRING, Result, w},
};
use windows_numerics::Vector2;

pub fn label(value: &str) -> String {
    value.graphemes(true).take(40).collect()
}

fn is_emoji(cluster: &str) -> bool {
    !cluster.contains('\u{fe0e}')
        && (cluster.contains(['\u{fe0f}', '\u{20e3}'])
            || matches!(
                cluster.chars().next(),
                Some('\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{231a}'..='\u{231b}')
            ))
}

pub fn contains(text: &str) -> bool {
    text.graphemes(true).any(is_emoji)
}

fn layout(
    text: &str,
    style: &Settings,
    font: i32,
    width: f32,
    height: f32,
) -> Result<IDWriteTextLayout> {
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let family = HSTRING::from(&style.font);
        let format = factory.CreateTextFormat(
            &family,
            None,
            if style.bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            font as f32,
            w!("zh-CN"),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let utf16: Vec<_> = text.encode_utf16().collect();
        let layout = factory.CreateTextLayout(&utf16, &format, width, height)?;
        // DirectWrite ranges are measured in UTF-16 code units, not UTF-8 bytes.
        let mut start = 0;
        for cluster in text.graphemes(true) {
            let length = cluster.encode_utf16().count() as u32;
            if is_emoji(cluster) {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: start,
                    length,
                };
                layout.SetFontFamilyName(w!("Segoe UI Emoji"), range)?;
                layout.SetFontWeight(DWRITE_FONT_WEIGHT_NORMAL, range)?;
                layout.SetFontSize((font as f32 * 1.15).min(height), range)?;
            }
            start += length;
        }
        Ok(layout)
    }
}
pub fn measure(text: &str, style: &Settings, font: i32, height: i32) -> Result<i32> {
    let l = layout(text, style, font, 16384., height as f32)?;
    let mut metrics = DWRITE_TEXT_METRICS::default();
    unsafe {
        l.GetMetrics(&mut metrics)?;
    }
    Ok(metrics.widthIncludingTrailingWhitespace.ceil() as i32)
}

pub fn paint(dc: HDC, r: RECT, text: &str, style: &Settings, font: i32, rgb: u32) -> Result<()> {
    unsafe {
        let layout = layout(
            text,
            style,
            font,
            (r.right - r.left) as f32,
            (r.bottom - r.top) as f32,
        )?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.,
            dpiY: 96.,
            ..Default::default()
        })?;
        target.BindDC(dc, &r)?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let channel = |n: u32| ((rgb >> n) & 255) as f32 / 255.;
        let brush = target.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: channel(16),
                g: channel(8),
                b: channel(0),
                a: 1.,
            },
            None,
        )?;
        target.BeginDraw();
        target.Clear(Some(&D2D1_COLOR_F::default()));
        target.DrawTextLayout(
            Vector2::default(),
            &layout,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
        target.EndDraw(None, None)
    }
}
#[test]
fn complete_sequences() {
    let text = "A".repeat(39) + "👩🏽‍💻Z";
    assert!(label(&text).ends_with("👩🏽‍💻"));
    assert!(contains("❤️ 55%"));
    assert!(!contains("CPU 15%"));
}
#[test]
fn color_on_dib() {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 96,
                biHeight: -32,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, bitmap.into());
        let style = Settings::default();
        paint(
            dc,
            RECT {
                left: 0,
                top: 0,
                right: 96,
                bottom: 32,
            },
            "🔥 88%",
            &style,
            18,
            0xffffff,
        )
        .unwrap();
        let _ = GdiFlush();
        let colored = std::slice::from_raw_parts(bits.cast::<u32>(), 96 * 32)
            .iter()
            .any(|&p| p >> 24 > 100 && ((p >> 16) & 255) > (p & 255) + 50);
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        assert!(colored, "expected a colored emoji on transparent BGRA");
    }
}

//! Text for the overlay in a real font, anti-aliased: Windows draws it with
//! GDI into a small bitmap of ours (white on black), and its brightness is
//! the coverage the overlay blends its colour with. Bahnschrift (the DIN-like
//! face Windows 10 and 11 ship) where it is installed; Windows picks the
//! nearest face where it is not.

use std::collections::HashMap;
use std::sync::Mutex;

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
    GetTextExtentPoint32W, HFONT, HGDIOBJ, OPAQUE, OUT_TT_PRECIS, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, TextOutW,
};
use windows::core::w;

/// A line of text: coverage, 0 to 255, a byte a pixel, row after row.
pub(super) struct Bitmap {
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) coverage: Vec<u8>,
}

/// The fonts made so far, by pixel height and weight (raw handles: they
/// live for the run).
static FONTS: Mutex<Option<HashMap<(u32, u32), isize>>> = Mutex::new(None);

fn font(px: u32, weight: u32) -> HFONT {
    let mut fonts = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    let fonts = fonts.get_or_insert_with(HashMap::new);
    if let Some(&f) = fonts.get(&(px, weight)) {
        return HFONT(f as *mut _);
    }
    // SAFETY: plain creation; a negative height is the characters' own height in pixels.
    let f = unsafe {
        CreateFontW(
            -(px as i32),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Bahnschrift"),
        )
    };
    fonts.insert((px, weight), f.0 as isize);
    f
}

/// Font weights.
pub(super) const REGULAR: u32 = 400;
pub(super) const SEMIBOLD: u32 = 600;
pub(super) const BOLD: u32 = 700;

/// `text` drawn `px` pixels high in `weight`; `None` where GDI refuses.
pub(super) fn render(text: &str, px: u32, weight: u32) -> Option<Bitmap> {
    if text.is_empty() {
        return Some(Bitmap { w: 0, h: 0, coverage: Vec::new() });
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let f = font(px, weight);
    // SAFETY: a memory DC and a DIB of ours, selected, drawn into, read and
    // deleted here; GDI is done with the bits after `GdiFlush`.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let old_font = SelectObject(dc, HGDIOBJ(f.0));
        let mut size = SIZE::default();
        let measured = GetTextExtentPoint32W(dc, &wide, &mut size).as_bool();
        let (w, h) = (size.cx.max(1) as u32 + px / 4, size.cy.max(1) as u32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                // Top-down rows.
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let result = if measured
            && let Ok(dib) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            let old_bitmap = SelectObject(dc, HGDIOBJ(dib.0));
            SetBkMode(dc, OPAQUE);
            SetBkColor(dc, COLORREF(0));
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let drawn = TextOutW(dc, 0, 0, &wide).as_bool();
            let _ = GdiFlush();
            let out = (drawn && !bits.is_null()).then(|| {
                let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                // Green: GDI's grey anti-aliasing puts the same in all three.
                let coverage = pixels.chunks_exact(4).map(|p| p[1]).collect();
                Bitmap { w, h, coverage }
            });
            SelectObject(dc, old_bitmap);
            let _ = DeleteObject(HGDIOBJ(dib.0));
            out
        } else {
            None
        };
        SelectObject(dc, old_font);
        let _ = DeleteDC(dc);
        result
    }
}

/// How wide `text` is drawn `px` high in `weight` (0 where GDI refuses).
pub(super) fn width(text: &str, px: u32, weight: u32) -> u32 {
    render(text, px, weight).map_or(0, |b| b.w)
}

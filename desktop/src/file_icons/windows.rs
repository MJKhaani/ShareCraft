use super::*;
use gpui::ImageFormat;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::{
        Shell::*,
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
    },
};

pub(super) fn lookup(kind: &Kind) -> Option<Image> {
    let (name, attrs) = match kind {
        Kind::Folder => ("folder".into(), FILE_ATTRIBUTE_DIRECTORY),
        Kind::File(ext) => (format!("item.{ext}"), FILE_ATTRIBUTE_NORMAL),
    };
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: Synthetic, terminated name and USEFILEATTRIBUTES request only
    // the registered type. The returned icon belongs to us, not the shell.
    unsafe {
        let init = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let mut info = SHFILEINFOW::default();
        let found = SHGetFileInfoW(
            name.as_ptr(),
            attrs,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | SHGFI_LARGEICON,
        );
        let pixels = if found != 0 && !info.hIcon.is_null() {
            let result = raster(info.hIcon);
            DestroyIcon(info.hIcon);
            result
        } else {
            None
        };
        if init >= 0 {
            CoUninitialize();
        }
        let mut buf = std::io::Cursor::new(Vec::new());
        pixels?.write_to(&mut buf, image::ImageFormat::Png).ok()?;
        Some(Image::from_bytes(ImageFormat::Png, buf.into_inner()))
    }
}
fn raster(icon: HICON) -> Option<image::RgbaImage> {
    const SIDE: i32 = 32;
    const LEN: usize = (SIDE * SIDE * 4) as usize;
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = SIDE;
    info.bmiHeader.biHeight = -SIDE;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    // SAFETY: A top-down 32-bit DIB has exactly SIDE*4 bytes per row.
    // GDI is flushed before CPU access and the old bitmap restored before deletion.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let result = (|| {
            if old.is_null() || bits.is_null() {
                return None;
            }
            let draw = |background: u8| {
                bits.cast::<u8>().write_bytes(background, LEN);
                if DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, null_mut(), DI_NORMAL) == 0
                    || GdiFlush() == 0
                {
                    return None;
                }
                Some(std::slice::from_raw_parts(bits.cast::<u8>(), LEN).to_vec())
            };
            // White/black composites recover alpha for both masked and ARGB icons.
            let mut rgba = draw(0)?;
            let white = draw(255)?;
            for (p, w) in rgba.chunks_exact_mut(4).zip(white.chunks_exact(4)) {
                let alpha = 255 - w[0].saturating_sub(p[0]);
                p.swap(0, 2);
                p[3] = alpha;
                if alpha > 0 {
                    for c in &mut p[..3] {
                        *c = ((*c as u16 * 255) / alpha as u16).min(255) as u8;
                    }
                }
            }
            image::RgbaImage::from_raw(SIDE as u32, SIDE as u32, rgba)
        })();
        if !old.is_null() {
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        result
    }
}

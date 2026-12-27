//! The picture Windows shows for a file, a folder or an app
//! (docs/specs/dock.md §6). It may read a slow disk: call it from a worker
//! thread, never the UI thread.

use std::ffi::c_void;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::core::{Error, HSTRING, Result};

use crate::image::Decoded;
use crate::shell::in_com;

/// The largest side asked for.
pub const MAX_SIDE: u32 = 256;

/// The icon of `target`, a path or a `shell:` name, `side` pixels square or
/// what Windows has nearest to that.
pub fn extract(target: &str, side: u32) -> Result<Decoded> {
    let side = side.clamp(16, MAX_SIDE) as i32;
    in_com(|| {
        // SAFETY: COM is entered on this thread; the name is NUL-terminated
        // and lives through the call.
        let factory: IShellItemImageFactory =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(target), None)? };
        // SAFETY: the bitmap is ours to delete, which `pixels` leaves to us.
        let bitmap = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY)? };
        let decoded = pixels(bitmap);
        // SAFETY: made for us above and used by nothing any more.
        let _ = unsafe { DeleteObject(bitmap.into()) };
        decoded
    })
}

/// `bitmap` as premultiplied RGBA, rows from the top.
fn pixels(bitmap: HBITMAP) -> Result<Decoded> {
    let mut about = BITMAP::default();
    // SAFETY: a struct of the size said, for a bitmap handle.
    let got = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut about).cast::<c_void>()),
        )
    };
    let (width, height) = (about.bmWidth, about.bmHeight.abs());
    // More than was asked for is refused before room is made for it.
    let most = 4 * MAX_SIDE as i32;
    if got == 0 || !(1..=most).contains(&width) || !(1..=most).contains(&height) {
        return Err(Error::from_thread());
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: rows from the top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: the buffer is exactly width × height 32-bit pixels, as the
    // header says; the device context is made and deleted here.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(rgba.as_mut_ptr().cast::<c_void>()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    if lines == 0 {
        return Err(Error::from_thread());
    }
    // An old icon has no alpha at all: it is solid.
    let solid = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        if solid {
            pixel[3] = 255;
        } else {
            // Drawn as premultiplied, which no channel may be over.
            for c in 0..3 {
                pixel[c] = pixel[c].min(pixel[3]);
            }
        }
    }
    Ok(Decoded {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_a_folder_and_the_recycle_bin_have_icons() {
        let windows = std::env::var("SystemRoot").unwrap();
        for target in [
            format!(r"{windows}\explorer.exe"),
            windows,
            "shell:RecycleBinFolder".to_owned(),
        ] {
            let icon = extract(&target, 64).unwrap();
            assert_eq!((icon.width, icon.height), (64, 64), "{target}");
            assert_eq!(icon.rgba.len(), 64 * 64 * 4);
            let pixels = icon.rgba.as_chunks::<4>().0;
            assert!(pixels.iter().any(|p| p[3] == 255), "{target}");
            assert!(pixels.iter().any(|p| p[3] == 0), "{target}");
            assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
        }
    }

    #[test]
    fn what_is_not_there_is_an_error() {
        assert!(extract(r"C:\no such folder\nothing.exe", 64).is_err());
    }
}

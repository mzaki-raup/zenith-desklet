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
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
};
use windows::core::{Error, HSTRING, Result};

use crate::image::Decoded;
use crate::shell::in_com;

/// The largest side asked for, of an icon and of a preview.
pub const MAX_SIDE: u32 = 256;
pub const MAX_PREVIEW: u32 = 1024;

/// The icon of `target`, a path or a `shell:` name, `side` pixels square or
/// what Windows has nearest to that.
pub fn extract(target: &str, side: u32) -> Result<Decoded> {
    image(target, side.clamp(16, MAX_SIDE), SIIGBF_ICONONLY)
}

/// What File Explorer shows of what is in the file `path` (ADR-049), in its
/// own shape and no more than `side` pixels a side; an error if there is no
/// preview of it. With `kept_only` only one Windows has already: the file is
/// not opened then, which for one in the cloud would fetch it.
pub fn preview(path: &str, side: u32, kept_only: bool) -> Result<Decoded> {
    let how = if kept_only {
        SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY
    } else {
        SIIGBF_THUMBNAILONLY
    };
    image(path, side.clamp(16, MAX_PREVIEW), how)
}

fn image(target: &str, side: u32, how: SIIGBF) -> Result<Decoded> {
    let side = side as i32;
    in_com(|| {
        // SAFETY: COM is entered on this thread; the name is NUL-terminated
        // and lives through the call.
        let factory: IShellItemImageFactory =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(target), None)? };
        // SAFETY: the bitmap is ours to delete, which `pixels` leaves to us.
        let bitmap = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, how)? };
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
    let most = MAX_PREVIEW as i32;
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
    fn a_picture_has_a_preview_in_its_shape_and_a_text_without_one_has_none() {
        let folder = std::env::temp_dir().join(format!("zenith-preview-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // 400 x 200, all of it one blue.
        let (w, h) = (400u32, 200u32);
        let mut bmp = b"BM".to_vec();
        bmp.extend((54 + w * h * 4).to_le_bytes());
        bmp.extend([0; 4]);
        for n in [54, 40, w, h] {
            bmp.extend(n.to_le_bytes());
        }
        bmp.extend([1, 0, 32, 0]);
        bmp.extend([0; 24]);
        for _ in 0..w * h {
            bmp.extend([200, 40, 20, 255]);
        }
        let picture = folder.join("wide.bmp");
        std::fs::write(&picture, bmp).unwrap();
        let seen = preview(&picture.to_string_lossy(), 100, false).unwrap();
        assert_eq!((seen.width, seen.height), (100, 50));
        let middle = &seen.rgba[(25 * 100 + 50) * 4..][..4];
        assert!(
            middle[2] > 150 && middle[0] < 60 && middle[3] == 255,
            "{middle:?}"
        );

        let unknown = folder.join("what.zenithtest");
        std::fs::write(&unknown, "no preview").unwrap();
        assert!(preview(&unknown.to_string_lossy(), 100, false).is_err());
        // Never seen by Windows, so there is none that it kept.
        assert!(preview(&unknown.to_string_lossy(), 100, true).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_is_not_there_is_an_error() {
        assert!(extract(r"C:\no such folder\nothing.exe", 64).is_err());
    }
}

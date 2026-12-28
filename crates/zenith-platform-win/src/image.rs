//! Image files decoded to pixels through Windows' own decoder, WIC
//! (docs/specs/elements.md §8, ADR-026). A file is checked before anything
//! is decoded: its size, what its first bytes say it is (never its
//! extension), and how many pixels it would become. Decoding blocks:
//! call it from a worker thread, never the UI thread.

use std::path::Path;

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};

/// The largest file read.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The most pixels decoded (4096 × 4096), and the longest side.
pub const MAX_PIXELS: u64 = 4096 * 4096;
pub const MAX_SIDE: u32 = 16_384;
/// How many sizes of an icon are looked at.
const MAX_FRAMES: u32 = 64;
const ICO: &[u8] = b"\x00\x00\x01\x00";

/// A decoded picture: premultiplied RGBA, four bytes a pixel, rows from
/// the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("the file could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("the file is {bytes} bytes; the limit is 20 MB")]
    TooLarge { bytes: u64 },
    #[error("the file is not a PNG, JPEG, BMP, GIF or ICO image")]
    NotAnImage,
    #[error(
        "the image is {width} x {height} pixels; the limit is 4096 x 4096 in all and 16384 on a side"
    )]
    TooManyPixels { width: u32, height: u32 },
    #[error("Windows could not decode the image: {0}")]
    Decode(#[from] windows::core::Error),
}

/// Reads and decodes the image file at `path`.
pub fn decode(path: &Path) -> Result<Decoded, ImageError> {
    // Before a byte of it is read.
    check_len(std::fs::metadata(path)?.len())?;
    decode_bytes(&std::fs::read(path)?)
}

/// Decodes an image file's bytes; if it has several frames, the first, or
/// an icon's largest.
pub fn decode_bytes(bytes: &[u8]) -> Result<Decoded, ImageError> {
    check_len(bytes.len() as u64)?;
    if !is_image(bytes) {
        return Err(ImageError::NotAnImage);
    }
    let _com = Com::enter()?;
    // SAFETY: COM is initialised on this thread for as long as `_com`
    // lives; `bytes` outlives the stream that reads from it, and the
    // buffer handed to CopyPixels is exactly stride × height long.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let mut frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0u32, 0u32);
        frame.GetSize(&mut width, &mut height)?;
        if bytes.starts_with(ICO) {
            for n in 1..decoder.GetFrameCount()?.min(MAX_FRAMES) {
                let other = decoder.GetFrame(n)?;
                let (mut w, mut h) = (0u32, 0u32);
                other.GetSize(&mut w, &mut h)?;
                if w > width {
                    (frame, width, height) = (other, w, h);
                }
            }
        }
        // Before any pixel is decoded.
        check_size(width, height)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut rgba)?;
        Ok(Decoded {
            width,
            height,
            rgba,
        })
    }
}

fn check_len(bytes: u64) -> Result<(), ImageError> {
    if bytes > MAX_FILE_BYTES {
        return Err(ImageError::TooLarge { bytes });
    }
    Ok(())
}

fn check_size(width: u32, height: u32) -> Result<(), ImageError> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_PIXELS || width > MAX_SIDE || height > MAX_SIDE {
        return Err(ImageError::TooManyPixels { width, height });
    }
    Ok(())
}

/// Whether `bytes` start as a PNG, JPEG, BMP, GIF or ICO file does.
fn is_image(bytes: &[u8]) -> bool {
    const MAGIC: [&[u8]; 6] = [
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff",
        b"BM",
        b"GIF87a",
        b"GIF89a",
        ICO,
    ];
    MAGIC.iter().any(|magic| bytes.starts_with(magic))
}

/// COM on this thread, for as long as it lives.
pub(crate) struct Com {
    leave: bool,
}

impl Com {
    pub(crate) fn enter() -> Result<Self, ImageError> {
        // SAFETY: balanced by CoUninitialize in `drop` when it succeeded.
        let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if entered == RPC_E_CHANGED_MODE {
            // The thread already has COM, in its other mode; that will do,
            // and it is not ours to leave.
            return Ok(Self { leave: false });
        }
        entered.ok()?;
        Ok(Self { leave: true })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.leave {
            // SAFETY: pairs with the successful CoInitializeEx in `enter`.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/icon/png/zenithdesklet-32.png"
    );

    #[test]
    fn a_png_is_decoded_to_premultiplied_rgba() {
        let picture = decode(Path::new(ICON)).unwrap();
        assert_eq!((picture.width, picture.height), (32, 32));
        assert_eq!(picture.rgba.len(), 32 * 32 * 4);
        // Something is drawn, and no channel is brighter than its alpha.
        assert!(picture.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert!(
            picture
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
        );
    }

    #[test]
    fn an_ico_is_decoded_whatever_it_is_called() {
        let ico = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icon/ZenithDesklet.ico"
        ))
        .unwrap();
        let picture = decode_bytes(&ico).unwrap();
        assert!(picture.width >= 16 && picture.width == picture.height);
    }

    #[test]
    fn a_file_that_is_not_an_image_is_refused_before_windows_sees_it() {
        let readme = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(matches!(decode(&readme), Err(ImageError::NotAnImage)));
        assert!(matches!(decode_bytes(b""), Err(ImageError::NotAnImage)));
        assert!(matches!(
            decode_bytes(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Err(ImageError::NotAnImage)
        ));
    }

    #[test]
    fn a_damaged_image_is_an_error_not_a_crash() {
        // A PNG's first bytes, then nothing a decoder can use.
        let mut cut = std::fs::read(ICON).unwrap();
        cut.truncate(40);
        assert!(matches!(decode_bytes(&cut), Err(ImageError::Decode(_))));
        let mut noise = b"\x89PNG\r\n\x1a\n".to_vec();
        noise.extend((0..2000u32).map(|i| (i * 37 % 251) as u8));
        assert!(matches!(decode_bytes(&noise), Err(ImageError::Decode(_))));
    }

    #[test]
    fn a_missing_file_is_a_read_error() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-image.png");
        assert!(matches!(decode(&missing), Err(ImageError::Read(_))));
    }

    #[test]
    fn the_limits_are_checked() {
        assert!(check_len(MAX_FILE_BYTES).is_ok());
        assert!(matches!(
            check_len(MAX_FILE_BYTES + 1),
            Err(ImageError::TooLarge { .. })
        ));
        assert!(check_size(4096, 4096).is_ok());
        assert!(check_size(16_384, 1024).is_ok());
        for (w, h) in [
            (4097, 4096),
            (16_385, 1),
            (1, 16_385),
            (0, 10),
            (u32::MAX, u32::MAX),
        ] {
            assert!(
                matches!(check_size(w, h), Err(ImageError::TooManyPixels { .. })),
                "{w} x {h}"
            );
        }
    }

    #[test]
    fn decoding_works_on_a_thread_that_has_no_com_yet() {
        let picture = std::thread::spawn(|| decode(Path::new(ICON)))
            .join()
            .unwrap()
            .unwrap();
        assert_eq!(picture.width, 32);
    }
}

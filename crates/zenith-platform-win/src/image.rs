//! Image files decoded to pixels through Windows' own decoder, WIC
//! (docs/specs/elements.md §8, ADR-026). A file is checked before anything
//! is decoded: its size, what its first bytes say it is (never its
//! extension), and how many pixels it has. One with more than are wanted is
//! shrunk as it is decoded. Decoding blocks:
//! call it from a worker thread, never the UI thread.

use std::path::Path;

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppPRGBA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::Interface;

/// The largest file read of those in the data folder, which a skin or a
/// pack may have brought.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The largest file read of those the user chose (CR-0008).
pub const MAX_CHOSEN_BYTES: u64 = 256 * 1024 * 1024;
/// The most pixels a picture is decoded to (4096 × 4096): a larger one is
/// shrunk to that.
pub const MAX_PIXELS: u64 = 4096 * 4096;
/// The most pixels it may have in its file, and its longest side: Windows
/// may need all of it in memory to shrink it. One the user chose may have
/// what the largest cameras make.
const MAX_FILE_PIXELS: u64 = 8192 * 8192;
const MAX_CHOSEN_PIXELS: u64 = 16_384 * 12_288;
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
    #[error("the file is {bytes} bytes; the limit is {} MB", .most >> 20)]
    TooLarge { bytes: u64, most: u64 },
    #[error("the file is not a PNG, JPEG, BMP, GIF or ICO image")]
    NotAnImage,
    #[error(
        "the image is {width} x {height} pixels; the limit is {} million in all and 16384 on a side",
        .most / 1_000_000
    )]
    TooManyPixels { width: u32, height: u32, most: u64 },
    #[error("Windows could not decode the image: {0}")]
    Decode(#[from] windows::core::Error),
}

/// Reads and decodes the image file at `path`.
pub fn decode(path: &Path) -> Result<Decoded, ImageError> {
    // Before a byte of it is read.
    check_len(std::fs::metadata(path)?.len(), MAX_FILE_BYTES)?;
    decode_bytes(&std::fs::read(path)?)
}

/// Reads the image file at `path`, which the user chose, for
/// [`decode_chosen`].
pub fn read_chosen(path: &Path) -> Result<Vec<u8>, ImageError> {
    check_len(std::fs::metadata(path)?.len(), MAX_CHOSEN_BYTES)?;
    Ok(std::fs::read(path)?)
}

/// Decodes an image file's bytes; if it has several frames, the first, or
/// an icon's largest.
pub fn decode_bytes(bytes: &[u8]) -> Result<Decoded, ImageError> {
    check_len(bytes.len() as u64, MAX_FILE_BYTES)?;
    decode_to_fit(bytes, MAX_FILE_PIXELS).map(|(picture, _)| picture)
}

/// As [`decode_bytes`] for a file the user chose, which may be larger, and
/// whether it was shrunk.
pub fn decode_chosen(bytes: &[u8]) -> Result<(Decoded, bool), ImageError> {
    check_len(bytes.len() as u64, MAX_CHOSEN_BYTES)?;
    decode_to_fit(bytes, MAX_CHOSEN_PIXELS)
}

fn decode_to_fit(bytes: &[u8], most: u64) -> Result<(Decoded, bool), ImageError> {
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
        let (w, h) = fit(width, height, most)?;
        let shrunk = (w, h) != (width, height);
        let source: IWICBitmapSource = if shrunk {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
            scaler.cast()?
        } else {
            frame.cast()?
        };
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut rgba)?;
        let picture = Decoded {
            width: w,
            height: h,
            rgba,
        };
        Ok((picture, shrunk))
    }
}

/// `picture` as the bytes of a JPEG file, over black where it is clear.
pub fn encode_jpeg(picture: &Decoded) -> Result<Vec<u8>, ImageError> {
    // A premultiplied colour is what it is over black.
    let pixels = picture.rgba.as_chunks::<4>().0;
    let bgr: Vec<u8> = pixels.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    let _com = Com::enter()?;
    // SAFETY: COM is initialised on this thread for as long as `_com`
    // lives; the pixels are stride × height long, the pointers are to
    // locals, and no more is read back than `jpeg` holds.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.SetSize(picture.width, picture.height)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(picture.height, picture.width * 3, &bgr)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut length = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut jpeg = vec![0u8; length as usize];
        let mut read = 0u32;
        stream
            .Read(jpeg.as_mut_ptr().cast(), jpeg.len() as u32, Some(&mut read))
            .ok()?;
        jpeg.truncate(read as usize);
        Ok(jpeg)
    }
}

fn check_len(bytes: u64, most: u64) -> Result<(), ImageError> {
    if bytes > most {
        return Err(ImageError::TooLarge { bytes, most });
    }
    Ok(())
}

/// The size a picture of `width` × `height` is decoded to: its own, or in
/// the same shape with no more than [`MAX_PIXELS`]. It may have `most`.
fn fit(width: u32, height: u32, most: u64) -> Result<(u32, u32), ImageError> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > most || width > MAX_SIDE || height > MAX_SIDE {
        return Err(ImageError::TooManyPixels {
            width,
            height,
            most,
        });
    }
    if pixels <= MAX_PIXELS {
        return Ok((width, height));
    }
    let by = (MAX_PIXELS as f64 / pixels as f64).sqrt();
    // Down, so that it is never over the limit.
    let side = |long: u32| ((f64::from(long) * by) as u32).max(1);
    Ok((side(width), side(height)))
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
        for most in [MAX_FILE_BYTES, MAX_CHOSEN_BYTES] {
            assert!(check_len(most, most).is_ok());
            assert!(matches!(
                check_len(most + 1, most),
                Err(ImageError::TooLarge { .. })
            ));
        }
        let why = check_len(MAX_CHOSEN_BYTES + 1, MAX_CHOSEN_BYTES).unwrap_err();
        assert!(why.to_string().ends_with("the limit is 256 MB"), "{why}");
        let fit = |w, h| super::fit(w, h, MAX_FILE_PIXELS);
        assert_eq!(fit(4096, 4096).unwrap(), (4096, 4096));
        assert_eq!(fit(16_384, 1024).unwrap(), (16_384, 1024));
        // A picture the user chose may have more.
        assert!(super::fit(16_384, 12_288, MAX_CHOSEN_PIXELS).is_ok());
        assert!(super::fit(16_384, 12_289, MAX_CHOSEN_PIXELS).is_err());
        for (w, h) in [
            (8193, 8192),
            (16_385, 1),
            (1, 16_385),
            (0, 10),
            (u32::MAX, u32::MAX),
        ] {
            assert!(
                matches!(fit(w, h), Err(ImageError::TooManyPixels { .. })),
                "{w} x {h}"
            );
        }
    }

    #[test]
    fn a_large_picture_is_shrunk_in_its_shape_to_the_limit() {
        // Pictures the owner's Zenith refused, and the largest there can be.
        for (w, h) in [
            (6000, 4000),
            (7680, 4320),
            (9000, 6000),
            (8192, 8192),
            (16_384, 12_288),
        ] {
            let (to_w, to_h) = fit(w, h, MAX_CHOSEN_PIXELS).unwrap();
            let pixels = u64::from(to_w) * u64::from(to_h);
            assert!(pixels <= MAX_PIXELS && pixels > MAX_PIXELS * 99 / 100);
            let shape = |w: u32, h: u32| f64::from(w) / f64::from(h);
            assert!((shape(w, h) / shape(to_w, to_h) - 1.0).abs() < 0.001);
        }

        // 6000 x 4000 with a bit a pixel: the left half black, the right white.
        let row = 6000 / 8usize + 2;
        let mut bmp = b"BM".to_vec();
        bmp.extend((62 + row as u32 * 4000).to_le_bytes());
        bmp.extend([0; 4]);
        for word in [
            62u32,
            40,
            6000,
            4000,
            1 | 1 << 16,
            0,
            0,
            0,
            0,
            2,
            0,
            0,
            0x00FF_FFFF,
        ] {
            bmp.extend(word.to_le_bytes());
        }
        for _ in 0..4000 {
            bmp.extend((0..row).map(|n| if n < 375 { 0 } else { 0xFF }));
        }
        let (picture, shrunk) = decode_chosen(&bmp).unwrap();
        assert!(shrunk);
        assert_eq!((picture.width, picture.height), (5016, 3344));
        let at = |picture: &Decoded, x: usize| {
            let n = (1000 * picture.width as usize + x) * 4;
            picture.rgba[n..n + 4].to_vec()
        };
        assert_eq!(at(&picture, 1000), [0, 0, 0, 255]);
        assert_eq!(at(&picture, 4000), [255; 4]);

        // Kept as a JPEG it needs no more shrinking.
        let jpeg = encode_jpeg(&picture).unwrap();
        assert!(jpeg.len() as u64 <= MAX_FILE_BYTES);
        let (again, shrunk) = decode_chosen(&jpeg).unwrap();
        assert!(!shrunk);
        assert_eq!((again.width, again.height), (5016, 3344));
        assert!(at(&again, 1000)[0] < 5 && at(&again, 4000)[0] > 250);
    }

    #[test]
    fn a_jpeg_has_the_colours_of_the_picture() {
        let picture = Decoded {
            width: 32,
            height: 16,
            rgba: [200, 40, 10, 255].repeat(32 * 16),
        };
        let jpeg = encode_jpeg(&picture).unwrap();
        let again = decode_bytes(&jpeg).unwrap();
        assert_eq!((again.width, again.height), (32, 16));
        for (is, was) in again.rgba.iter().zip(&picture.rgba) {
            assert!(is.abs_diff(*was) < 8, "{is} was {was}");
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

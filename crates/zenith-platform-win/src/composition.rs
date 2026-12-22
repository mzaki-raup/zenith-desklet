//! A picture shown in a window through DirectComposition rather than GDI.
//!
//! Windows 11 24H2 gave Explorer's desktop window (`Progman`) no surface of
//! its own (`WS_EX_NOREDIRECTIONBITMAP`), so a window inside it that draws
//! through GDI or `UpdateLayeredWindow` is never shown. DirectComposition
//! content is composed by DWM whatever the parent, which is how the desktop
//! backdrop goes behind the icons (ADR-022).

use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{Interface, Result};

/// One window's DirectComposition content: a single visual holding a
/// picture. Lives on the thread that owns the window.
pub(crate) struct Composed {
    device: IDCompositionDevice,
    // Kept alive: the window shows the visual only while its target exists.
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    context: ID3D11DeviceContext,
}

impl Composed {
    /// Makes `hwnd` show DirectComposition content, on the graphics card if
    /// it can, otherwise drawn by the processor (WARP).
    pub(crate) fn new(hwnd: HWND) -> Result<Self> {
        let (d3d, context) =
            device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice = d3d.cast()?;
        // SAFETY: COM calls on objects made here; `hwnd` is our own window,
        // alive for as long as this value.
        unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual = device.CreateVisual()?;
            target.SetRoot(&visual)?;
            Ok(Self {
                device,
                _target: target,
                visual,
                context,
            })
        }
    }

    /// Shows `rgba` — premultiplied RGBA, `width` × `height` — at the
    /// window's top-left corner, in place of what was there.
    pub(crate) fn show(&self, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
        let mut bgra = Vec::with_capacity(rgba.len());
        for p in rgba.as_chunks::<4>().0 {
            bgra.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        // SAFETY: COM calls on objects this value owns. The texture
        // `BeginDraw` hands out is written only inside the box it gave
        // (offset by `at`, `width` × `height`), from a buffer of exactly
        // that many rows of `width * 4` bytes, before `EndDraw`.
        unsafe {
            let surface = self.device.CreateSurface(
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            let mut at = POINT::default();
            let texture: ID3D11Texture2D = surface.BeginDraw(None, &mut at)?;
            let (x, y) = (at.x as u32, at.y as u32);
            let place = D3D11_BOX {
                left: x,
                top: y,
                front: 0,
                right: x + width,
                bottom: y + height,
                back: 1,
            };
            self.context.UpdateSubresource(
                &texture,
                0,
                Some(&place),
                bgra.as_ptr().cast(),
                width * 4,
                0,
            );
            surface.EndDraw()?;
            self.visual.SetContent(&surface)?;
            self.device.Commit()
        }
    }
}

/// A Direct3D 11 device of `kind` that can draw BGRA, with its context.
fn device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    // SAFETY: the out pointers are to locals that outlive the call.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let fail = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
    Ok((device.ok_or_else(fail)?, context.ok_or_else(fail)?))
}

//! Spike 1b (FEAT-0005, DESIGN §5.2): the same 180×180 DIP widget,
//! presented with `WS_EX_NOREDIRECTIONBITMAP` + DirectComposition: a
//! premultiplied-alpha swap chain for composition, filled from the
//! `tiny-skia` buffer once a second.
//!
//! `cargo run --release -p zenith-platform-win --example spike_dcomp -- --seconds 60 --x 420 --y 200`
//! Drag it with the left button; right-click closes it.

#[path = "spike_common/mod.rs"]
mod spike_common;

use std::cell::RefCell;

use spike_common::{Options, draw_gauge, rgba_to_bgra_premul};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HTCAPTION,
    IDC_ARROW, KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetTimer, SetWindowPos, ShowWindow, TranslateMessage,
    WM_DESTROY, WM_DPICHANGED, WM_NCHITTEST, WM_NCRBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Interface, Result, w};

const TICK: usize = 1;

struct State {
    options: Options,
    pixmap: Pixmap,
    staging: Vec<u8>,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp: IDCompositionDevice,
    // Kept alive: dropping either detaches the swap chain from the window.
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    ticks: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn size_for(hwnd: HWND) -> u32 {
    // SAFETY: `hwnd` is this thread's live window.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    (180 * dpi).div_ceil(96)
}

fn create(hwnd: HWND, options: Options) -> Result<State> {
    let size = size_for(hwnd);
    // SAFETY: COM factory calls with valid out-parameters; every interface
    // is reference-counted by the `windows` crate.
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.expect("D3D11CreateDevice returned a device");
        let context = context.expect("D3D11CreateDevice returned a context");
        let dxgi: IDXGIDevice = device.cast()?;
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size,
            Height: size,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swap_chain = factory.CreateSwapChainForComposition(&device, &desc, None)?;
        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
        let visual = dcomp.CreateVisual()?;
        visual.SetContent(&swap_chain)?;
        target.SetRoot(&visual)?;
        dcomp.Commit()?;
        Ok(State {
            options,
            pixmap: Pixmap::new(size, size).expect("a non-zero size"),
            staging: vec![0; (size * size * 4) as usize],
            context,
            swap_chain,
            dcomp,
            _target: target,
            _visual: visual,
            ticks: 0,
        })
    }
}

fn present(state: &mut State) -> Result<()> {
    let size = state.pixmap.width();
    draw_gauge(&mut state.pixmap, state.ticks);
    rgba_to_bgra_premul(state.pixmap.data(), &mut state.staging);
    // SAFETY: the back buffer is a size×size BGRA texture; `staging` holds
    // exactly that many bytes with a row pitch of size×4, and outlives the
    // copy.
    unsafe {
        let buffer: ID3D11Texture2D = state.swap_chain.GetBuffer(0)?;
        state.context.UpdateSubresource(
            &buffer,
            0,
            None,
            state.staging.as_ptr().cast(),
            size * 4,
            0,
        );
        state.swap_chain.Present(1, DXGI_PRESENT(0)).ok()?;
    }
    Ok(())
}

fn resize(hwnd: HWND, state: &mut State) -> Result<()> {
    let size = size_for(hwnd);
    state.pixmap = Pixmap::new(size, size).expect("a non-zero size");
    state.staging = vec![0; (size * size * 4) as usize];
    // SAFETY: no back-buffer reference is held across this call; the window
    // is ours.
    unsafe {
        state.swap_chain.ResizeBuffers(
            2,
            size,
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_SWAP_CHAIN_FLAG(0),
        )?;
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            size as i32,
            size as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        state.dcomp.Commit()?;
    }
    present(state)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let done = STATE.with_borrow_mut(|s| {
                let Some(state) = s.as_mut() else {
                    return false;
                };
                state.ticks += 1;
                let _ = present(state);
                state.options.seconds.is_some_and(|n| state.ticks >= n)
            });
            if done {
                // SAFETY: our own window, from its own thread.
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut() {
                    let _ = resize(hwnd, state);
                }
            });
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: our timer on our window; then end the loop.
            unsafe {
                let _ = KillTimer(Some(hwnd), TICK);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() -> Result<()> {
    let options = Options::from_args();
    // SAFETY: process-wide setting made before any window exists; the
    // remaining calls create and drive this thread's one window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeDComp"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let (x, y) = (options.x, options.y);
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZenithSpikeDComp"),
            w!("Zenith spike: DirectComposition"),
            WS_POPUP,
            x,
            y,
            180,
            180,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let size = size_for(hwnd) as i32;
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            size,
            size,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        let mut state = create(hwnd, options)?;
        present(&mut state)?;
        STATE.with_borrow_mut(|s| *s = Some(state));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TICK, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

//! Spike backend B: Windows Graphics Capture для окна с заданным заголовком.
//! Печатает факты: поддержка, размер, число кадров за 3 с, результат `SetIsBorderRequired`.
//! Запуск: capture-spike "<точный заголовок окна>"

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{factory, Interface, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

fn main() -> windows::core::Result<()> {
    let title = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "SpikeWindow".into());
    println!(
        "GraphicsCaptureSession::IsSupported = {}",
        GraphicsCaptureSession::IsSupported()?
    );

    let hwnd = unsafe { FindWindowW(None, &HSTRING::from(&title)) }?;
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // Захват окна по HWND — без системного пикера и диалога согласия.
    let item: GraphicsCaptureItem = match unsafe { interop.CreateForWindow(hwnd) } {
        Ok(i) => i,
        Err(e) => {
            println!("CreateForWindow: ОШИБКА {e}");
            return Ok(());
        }
    };
    let size = item.Size()?;
    println!("item size = {}x{}", size.Width, size.Height);

    let mut device: Option<ID3D11Device> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    let dxgi: IDXGIDevice = device.expect("device").cast()?;
    let d3d: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;

    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &d3d,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    )?;
    let frames = Arc::new(AtomicU32::new(0));
    let counter = frames.clone();
    pool.FrameArrived(&TypedEventHandler::new(
        move |p: windows::core::Ref<'_, Direct3D11CaptureFramePool>, _| {
            if let Some(pool) = p.as_ref() {
                if pool.TryGetNextFrame().is_ok() {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(())
        },
    ))?;

    let session = pool.CreateCaptureSession(&item)?;
    println!(
        "SetIsBorderRequired(false): {:?}",
        session
            .SetIsBorderRequired(false)
            .map_err(|e| e.to_string())
    );
    let _ = session.SetIsCursorCaptureEnabled(false);
    let t0 = Instant::now();
    session.StartCapture()?;
    std::thread::sleep(Duration::from_secs(3));
    let n = frames.load(Ordering::Relaxed);
    println!(
        "frames in {:.1}s = {n} (~{:.0} fps)",
        t0.elapsed().as_secs_f32(),
        n as f32 / t0.elapsed().as_secs_f32()
    );
    session.Close()?;
    pool.Close()?;
    Ok(())
}

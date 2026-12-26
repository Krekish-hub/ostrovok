//! Картинка чужого окна, даже уже свёрнутого. Свёрнутое окно снять нельзя, но Windows помнит его последний вид и отдаёт
//! миниатюрой. Кладём её в полный размер в своё окно далеко за краем экрана и снимаем это окно.
use windows::core::{factory, w, Interface, Result};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Заведомо дальше любого экрана.
const AWAY: i32 = -20_000;

pub struct Lens {
    host: HWND,
    thumb: isize,
    pool: Direct3D11CaptureFramePool,
    shot: GraphicsCaptureSession,
    /// Размер видимой части окна, пиксели.
    pub size: (u32, u32),
}

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

impl Lens {
    /// `frame`: видимая часть окна, если она известна. У развёрнутого окна картинка шире экрана на невидимые края, их срезаем.
    pub fn new(of: HWND, frame: Option<(i32, i32)>, d: &ID3D11Device) -> Result<Lens> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(plain), hInstance: module.into(), lpszClassName: w!("OstrovokLens"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            RegisterClassW(&class);
            let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let host = CreateWindowExW(style, w!("OstrovokLens"), None, WS_POPUP, AWAY, AWAY, 1, 1, None, None, Some(module.into()), None)?;
            Lens::open(host, of, frame, d).inspect_err(|_| {
                let _ = DestroyWindow(host);
            })
        }
    }

    unsafe fn open(host: HWND, of: HWND, frame: Option<(i32, i32)>, d: &ID3D11Device) -> Result<Lens> {
        SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA)?;
        // чёрное нутро становится прозрачным: скруглённые углы окна остаются скруглёнными
        DwmExtendFrameIntoClientArea(host, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 })?;
        let _ = DwmSetWindowAttribute(host, DWMWA_TRANSITIONS_FORCEDISABLED, &1i32 as *const i32 as _, 4);
        let thumb = DwmRegisterThumbnail(host, of)?;
        let rest = || -> Result<Lens> {
            let own = DwmQueryThumbnailSourceSize(thumb)?;
            let (x, y) = frame.filter(|f| own.cx > f.0 && own.cy > f.1).map_or((0, 0), |f| ((own.cx - f.0) / 2, (own.cy - f.1) / 2));
            let (w, h) = (own.cx - x * 2, own.cy - y * 2);
            if w < 8 || h < 8 {
                return Err(E_FAIL.into());
            }
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
                rcSource: RECT { left: x, top: y, right: x + w, bottom: y + h },
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(thumb, &p)?;
            SetWindowPos(host, Some(HWND_BOTTOM), AWAY, AWAY, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d.cast::<IDXGIDevice>()?)?.cast()?;
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(host)?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
            let shot = pool.CreateCaptureSession(&item)?;
            let _ = shot.SetIsCursorCaptureEnabled(false);
            let _ = shot.SetIsBorderRequired(false);
            shot.StartCapture()?;
            Ok(Lens { host, thumb, pool, shot, size: (w as u32, h as u32) })
        };
        rest().inspect_err(|_| {
            let _ = DwmUnregisterThumbnail(thumb);
        })
    }

    /// Свежая картинка, если с прошлого раза она изменилась.
    pub fn look(&self) -> Option<ID3D11Texture2D> {
        let mut last = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            last = Some(f);
        }
        let near: IDirect3DDxgiInterfaceAccess = last?.Surface().ok()?.cast().ok()?;
        unsafe { near.GetInterface() }.ok()
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        let _ = self.shot.Close();
        let _ = self.pool.Close();
        unsafe {
            let _ = DwmUnregisterThumbnail(self.thumb);
            let _ = DestroyWindow(self.host);
        }
    }
}

//! Картинка чужого окна, даже уже свёрнутого. Свёрнутое окно снять нельзя, но Windows помнит его последний вид и отдаёт
//! миниатюрой. Кладём её в полный размер в своё окно далеко за краем экрана и снимаем это окно.
use windows::core::{factory, w, Interface, Result};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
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
    from: (i32, i32),
}

/// Какой уголок картинки смотрим, когда ищем пустой край.
const EDGE: u32 = 32;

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
            aim(thumb, (x, y), (w, h))?;
            SetWindowPos(host, Some(HWND_BOTTOM), AWAY, AWAY, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d.cast::<IDXGIDevice>()?)?.cast()?;
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(host)?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
            let shot = pool.CreateCaptureSession(&item)?;
            let _ = shot.SetIsCursorCaptureEnabled(false);
            let _ = shot.SetIsBorderRequired(false);
            shot.StartCapture()?;
            Ok(Lens { host, thumb, pool, shot, size: (w as u32, h as u32), from: (x, y) })
        };
        rest().inspect_err(|_| {
            let _ = DwmUnregisterThumbnail(thumb);
        })
    }

    /// Развёрнутое окно выходит за края экрана, и Windows 11 отдаёт его картинку вместе с этим пустым краем, а размер
    /// называет без него: всё сдвинуто на несколько точек. Меряем этот край по самой картинке.
    pub fn edge(&self, d: &ID3D11Device, pic: &ID3D11Texture2D) -> Result<(i32, i32)> {
        if self.size.0 <= EDGE || self.size.1 <= EDGE {
            return Ok((0, 0));
        }
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: EDGE,
                Height: EDGE,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut near = None;
            d.CreateTexture2D(&desc, None, Some(&mut near))?;
            let near = near.ok_or(E_FAIL)?;
            let c = d.GetImmediateContext()?;
            c.CopySubresourceRegion(&near, 0, 0, 0, 0, pic, 0, Some(&D3D11_BOX { left: 0, top: 0, front: 0, right: EDGE, bottom: EDGE, back: 1 }));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(&near, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let solid = |x: u32, y: u32| *(m.pData as *const u8).add((y * m.RowPitch + x * 4 + 3) as usize) > 0;
            let empty = rim(solid);
            c.Unmap(&near, 0);
            Ok(empty)
        }
    }

    /// Смотреть правее и ниже на столько точек.
    pub fn shift(&mut self, by: (i32, i32)) -> Result<()> {
        self.from = (self.from.0 + by.0, self.from.1 + by.1);
        unsafe { aim(self.thumb, self.from, (self.size.0 as i32, self.size.1 as i32)) }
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

/// Какую часть чужого окна показывать.
unsafe fn aim(thumb: isize, (x, y): (i32, i32), (w, h): (i32, i32)) -> Result<()> {
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
        rcSource: RECT { left: x, top: y, right: x + w, bottom: y + h },
        fVisible: true.into(),
        opacity: 255,
        ..Default::default()
    };
    DwmUpdateThumbnailProperties(thumb, &p)
}

/// Ширина пустой полосы слева и сверху. Смотрим поодаль от угла: он бывает скруглён. Пусто всё: окно и правда прозрачное.
fn rim(solid: impl Fn(u32, u32) -> bool) -> (i32, i32) {
    let far = EDGE - 1;
    let x = (0..EDGE).find(|x| solid(*x, far));
    let y = (0..EDGE).find(|y| solid(far, *y));
    x.zip(y).map_or((0, 0), |(x, y)| (x as i32, y as i32))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_rim() {
        assert_eq!(rim(|x, y| x >= 8 && y >= 8), (8, 8));
        assert_eq!(rim(|_, _| true), (0, 0));
        assert_eq!(rim(|_, _| false), (0, 0));
        assert_eq!(rim(|x, y| x + y > 9), (0, 0), "скруглённый угол не край");
        assert_eq!(rim(|_, y| y >= 7), (0, 7));
    }
}

//! Картинка чужого окна, даже уже свёрнутого. Свёрнутое окно снять нельзя, но Windows помнит его последний вид и отдаёт
//! миниатюрой. Кладём её в полный размер в своё окно далеко за краем экрана и снимаем это окно.
use super::mesh::Gpu;
use std::time::{Duration, Instant};
use windows::core::{factory, w, Interface, Result};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, DXGI_ERROR_WAS_STILL_DRAWING};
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
    /// С какой точки картинки начинается видимая часть.
    pub from: (i32, i32),
}

/// Вид наших служебных окон: в списке окон им не место. Windows Server такие не снимает ни на какой видеокарте,
/// и проверкам там с `OSTROVOK_PLAIN` достаются обычные.
pub fn tool() -> WINDOW_EX_STYLE {
    if cfg!(test) && std::env::var_os("OSTROVOK_PLAIN").is_some() { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW }
}

/// Какой уголок картинки смотрим, когда ищем пустой край.
const EDGE: u32 = 32;

unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

impl Lens {
    /// `frame`: видимая часть окна, если она известна. У развёрнутого окна картинка шире экрана на невидимые края, их срезаем.
    /// `skip`: сколько пустого края слева и сверху у окна с такой видимой частью, если это уже меряли.
    pub fn new(of: HWND, frame: Option<(i32, i32)>, skip: impl Fn((i32, i32)) -> (i32, i32), d: &ID3D11Device) -> Result<Lens> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSW { lpfnWndProc: Some(plain), hInstance: module.into(), lpszClassName: w!("OstrovokLens"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            RegisterClassW(&class);
            let style = tool() | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let host = CreateWindowExW(style, w!("OstrovokLens"), None, WS_POPUP, AWAY, AWAY, 1, 1, None, None, Some(module.into()), None)?;
            Lens::open(host, of, frame, skip, d).inspect_err(|_| {
                let _ = DestroyWindow(host);
            })
        }
    }

    unsafe fn open(host: HWND, of: HWND, frame: Option<(i32, i32)>, skip: impl Fn((i32, i32)) -> (i32, i32), d: &ID3D11Device) -> Result<Lens> {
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
            let more = skip((w, h));
            let (x, y) = (x + more.0, y + more.1);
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

    /// Вокруг окна есть невидимое поле, за которое его тянут, а развёрнутое ещё и выходит за края экрана. Windows 11
    /// отдаёт картинку вместе с этим краем, а размер называет без него: всё сдвинуто на несколько точек, и справа с низом
    /// срезаны. Меряем этот край по самой картинке.
    pub fn edge(&self, gpu: &Gpu, pic: &ID3D11Texture2D) -> Result<(i32, i32)> {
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
            let (mut near, c) = (None, &gpu.c);
            gpu.d.CreateTexture2D(&desc, None, Some(&mut near))?;
            let near = near.ok_or(E_FAIL)?;
            let mut hold = gpu.hold();
            c.CopySubresourceRegion(&near, 0, 0, 0, 0, pic, 0, Some(&D3D11_BOX { left: 0, top: 0, front: 0, right: EDGE, bottom: EDGE, back: 1 }));
            c.Flush();
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            let from = Instant::now();
            // видеокарта ещё не закончила: ждём без замка, соседям надо рисовать
            while let Err(e) = c.Map(&near, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)) {
                drop(hold.take());
                if e.code() != DXGI_ERROR_WAS_STILL_DRAWING || from.elapsed() > Duration::from_millis(500) {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(1));
                hold = gpu.hold();
            }
            let empty = rim(|x: u32, y: u32| solid(*((m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize) as *const [u8; 4])));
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

/// Точка самого окна, а не его тени: тень чисто чёрная и полупрозрачная, а у кромки окна есть цвет.
fn solid(p: [u8; 4]) -> bool {
    p[3] >= 140 || p[..3].iter().any(|c| *c > 2)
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

/// Точки картинки BGRA и её размер.
#[cfg(test)]
pub fn read(d: &ID3D11Device, pic: &ID3D11Texture2D) -> Result<(Vec<u8>, usize, usize)> {
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        pic.GetDesc(&mut desc);
        (desc.Usage, desc.BindFlags, desc.MiscFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, 0, D3D11_CPU_ACCESS_READ.0 as u32);
        let mut near = None;
        d.CreateTexture2D(&desc, None, Some(&mut near))?;
        let near = near.ok_or(E_FAIL)?;
        let c = d.GetImmediateContext()?;
        c.CopyResource(&near, pic);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        c.Map(&near, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let (w, h) = (desc.Width as usize, desc.Height as usize);
        let all = (0..h).flat_map(|y| std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4).to_vec()).collect();
        c.Unmap(&near, 0);
        Ok((all, w, h))
    }
}

/// Даёт ли Windows снимать такое окно.
#[cfg(test)]
pub fn able(h: HWND) -> Result<()> {
    let item: GraphicsCaptureItem = unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(h)? };
    item.Size().map(|_| ())
}

/// Снять само окно, каким его видит Windows.
#[cfg(test)]
pub fn grab(h: HWND, d: &ID3D11Device) -> Result<(Vec<u8>, usize, usize)> {
    unsafe {
        let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d.cast::<IDXGIDevice>()?)?.cast()?;
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(h)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&rt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
        let shot = pool.CreateCaptureSession(&item)?;
        let _ = shot.SetIsCursorCaptureEnabled(false);
        let _ = shot.SetIsBorderRequired(false);
        shot.StartCapture()?;
        std::thread::sleep(std::time::Duration::from_millis(200));
        let mut last = None;
        while let Ok(f) = pool.TryGetNextFrame() {
            last = Some(f);
        }
        let near: IDirect3DDxgiInterfaceAccess = last.ok_or(E_FAIL)?.Surface()?.cast()?;
        let all = read(d, &near.GetInterface()?);
        shot.Close()?;
        pool.Close()?;
        all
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
        // так выглядит левый край на самом деле: семь точек тени, кромка, окно
        let row = [[0, 0, 0, 21], [0, 0, 0, 24], [0, 0, 0, 28], [0, 0, 0, 32], [0, 0, 0, 36], [0, 0, 0, 42], [0, 0, 0, 46], [47, 47, 47, 133], [31, 31, 31, 255]];
        assert_eq!(rim(|x, _| solid(row[x.min(8) as usize])), (7, 0));
        assert!(solid([0, 0, 0, 255]), "чёрное окно тоже окно");
    }
}

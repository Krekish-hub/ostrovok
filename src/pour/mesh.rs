//! Картинка окна на гибкой сетке: края сужаются к значку, окно стекает по этой воронке.
//! Считает видеокарта, края сглажены, уменьшенная картинка не рябит.
use crate::paint::{Card, Hold};
use std::cell::Cell;
use windows::core::{s, Interface, Result};
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, HMODULE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::{D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, D3D_DRIVER_TYPE_HARDWARE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;

/// Прямоугольник в пикселях листа.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

/// Строк в сетке. Края между строками прямые, при таком шаге изгиб уже не отличить от плавного.
const ROWS: usize = 72;
const VERTICES: usize = ROWS * 2 + 6;
/// Запас вокруг картинки под тень.
const PAD: f32 = 56.0;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Верх и низ картинки и насколько уже согнута воронка. Сначала низ дотягивается до значка, потом следом уходит верх.
fn pull(win: Spot, to: Spot, t: f32) -> (f32, f32, f32) {
    let low = ease(t / 0.5);
    let top = ease((t - 0.18) / 0.82);
    (win.t + (to.t - win.t) * top, win.b + (to.b - win.b) * low, ease(t / 0.42))
}

/// Края строки на высоте `y`.
fn edges(win: Spot, to: Spot, bend: f32, y: f32) -> (f32, f32) {
    let k = ease((y - win.t) / (to.t - win.t).max(1.0)) * bend;
    (win.l + (to.l - win.l) * k, win.r + (to.r - win.r) * k)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    p: [f32; 2],
    e: [f32; 4],
    v: f32,
}

#[repr(C)]
struct Look {
    size: [f32; 2],
    shade: f32,
    fade: f32,
    round: f32,
    blur: f32,
    none: [f32; 2],
}

/// Точки сетки: по две на строку, плюс по строке запаса сверху и снизу.
fn points(win: Spot, to: Spot, t: f32) -> Vec<Point> {
    let (top, low, bend) = pull(win, to, t);
    let row = |y: f32, v: f32| {
        let (l, r) = edges(win, to, bend, y);
        let e = [l, r, top, low];
        [Point { p: [l - PAD, y], e, v }, Point { p: [r + PAD, y], e, v }]
    };
    let mut all = Vec::with_capacity(VERTICES);
    all.extend(row(top - PAD, 0.0));
    for i in 0..=ROWS {
        let v = i as f32 / ROWS as f32;
        all.extend(row(top + (low - top) * v, v));
    }
    all.extend(row(low + PAD, 1.0));
    all
}

/// Видеокарта, на которой течёт окно. Настоящая одна на все наши окна, и команды ей идут под общим замком, а свои
/// настройки рисования мы ставим на время и убираем: на ней же рисует Direct2D. Делить нечего: берём свою, как всегда.
pub struct Gpu {
    pub d: ID3D11Device,
    pub c: ID3D11DeviceContext,
    all: Option<(ID3D11DeviceContext1, ID3DDeviceContextState, Card)>,
}

/// Пока жив, видеокарта наша, и настройки на ней свои.
struct Turn<'a> {
    gpu: &'a Gpu,
    was: Option<ID3DDeviceContextState>,
    _hold: Option<Hold>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let (Some((c, ..)), Some(was)) = (&self.gpu.all, &self.was) {
            unsafe { c.SwapDeviceContextState(was, None) };
        }
    }
}

impl Gpu {
    pub fn wake() -> Result<Gpu> {
        if let Some(g) = Card::shared().and_then(|c| Gpu::join(c).ok()) {
            return Ok(g);
        }
        let (mut d, mut c) = (None, None);
        // без видеокарты такое не потянуть: пусть сворачивает сама Windows
        unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))? };
        Ok(Gpu { d: d.ok_or(E_FAIL)?, c: c.ok_or(E_FAIL)?, all: None })
    }

    fn join(card: Card) -> Result<Gpu> {
        let (d, c) = card.bare();
        let mut own = None;
        unsafe {
            let _hold = card.hold();
            d.cast::<ID3D11Device1>()?.CreateDeviceContextState(0, &[d.GetFeatureLevel()], D3D11_SDK_VERSION, &ID3D11Device::IID, None, Some(&mut own))?;
        }
        Ok(Gpu { all: Some((c.cast()?, own.ok_or(E_FAIL)?, card)), d, c })
    }

    /// Для команд, которым настройки ни к чему.
    pub fn hold(&self) -> Option<Hold> {
        self.all.as_ref().map(|a| a.2.hold())
    }

    fn turn(&self) -> Turn<'_> {
        let (_hold, mut was) = (self.hold(), None);
        if let Some((c, own, _)) = &self.all {
            unsafe { c.SwapDeviceContextState(own, Some(&mut was)) };
        }
        Turn { gpu: self, was, _hold }
    }
}

/// Окно, в котором показываем.
struct Show {
    swap: IDXGISwapChain2,
    /// Экран готов принять кадр. Ждать его внутри показа нельзя: замок держал бы все остальные окна.
    ready: HANDLE,
    // то же, что у `Paint`, и по тем же причинам, см. `Paint::wait`
    free: Cell<bool>,
    owed: Cell<u32>,
    rush: Cell<bool>,
    screen: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

impl Show {
    fn new(h: HWND, size: (u32, u32), gpu: &Gpu) -> Result<Show> {
        unsafe {
            let dxgi: IDXGIDevice1 = gpu.d.cast()?;
            let _hold = gpu.hold();
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let want = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1),
                Height: size.1.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: FLAGS.0 as u32,
                ..Default::default()
            };
            let swap: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&gpu.d, &want, None)?.cast()?;
            swap.SetMaximumFrameLatency(1)?;
            let screen: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = screen.CreateTargetForHwnd(h, true)?;
            let visual = screen.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            screen.Commit()?;
            Ok(Show { ready: swap.GetFrameLatencyWaitableObject(), swap, free: Cell::new(false), owed: Cell::new(0), rush: Cell::new(false), screen: (screen, target, visual) })
        }
    }

    fn wait(&self) {
        if self.free.replace(true) {
            return;
        }
        let ready = |ms| unsafe { WaitForSingleObject(self.ready, ms) } == WAIT_OBJECT_0;
        if ready(60) {
            let mut more = self.owed.take();
            while ready(if more > 0 { 20 } else { 0 }) {
                more = more.saturating_sub(1);
            }
        } else {
            self.owed.set(self.owed.get() + 1);
            self.rush.set(true);
            crate::log::missed("окна");
        }
    }

    fn present(&self) -> Result<()> {
        self.free.set(false);
        unsafe { self.swap.Present(!self.rush.take() as u32, DXGI_PRESENT(0)).ok() }
    }
}

impl Drop for Show {
    fn drop(&mut self) {
        let (screen, target, visual) = &self.screen;
        unsafe {
            let _ = CloseHandle(self.ready);
            // иначе композитор держал бы кадры и дальше
            let _ = visual.SetContent(None);
            let _ = target.SetRoot(None);
            let _ = screen.Commit();
        }
    }
}

pub struct Mesh {
    show: Option<Show>,
    size: (u32, u32),
    /// Лист, на котором рисуем, если показывать негде.
    #[cfg(test)]
    leaf: Option<ID3D11Texture2D>,
    view: Option<ID3D11RenderTargetView>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    form: ID3D11InputLayout,
    list: ID3D11Buffer,
    look: ID3D11Buffer,
    // Содержимое собственных буферов сохраняется и после снятия привязок ClearState.
    geometry: Cell<Option<(Spot, Spot, f32)>>,
    uploaded_look: Cell<Option<[f32; 8]>>,
    #[cfg(test)]
    uploads: Cell<[u64; 2]>,
    soft: ID3D11SamplerState,
    mix: ID3D11BlendState,
    flat: ID3D11RasterizerState,
    pic: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, (u32, u32))>,
    /// Последнее поле: видеокарту отпускаем после всего, что на ней нарисовано.
    pub gpu: Gpu,
}

impl Mesh {
    pub fn new(h: HWND, size: (u32, u32), gpu: Gpu) -> Result<Mesh> {
        Mesh::ready(Some(Show::new(h, size, &gpu)?), size, gpu)
    }

    /// Всё, кроме окна. Это дело самого устройства, а не его очереди команд, и замок тут не нужен.
    fn ready(show: Option<Show>, size: (u32, u32), gpu: Gpu) -> Result<Mesh> {
        unsafe {
            let d = &gpu.d;
            let (code_v, code_p) = (include_bytes!("vs.cso"), include_bytes!("ps.cso"));
            let (mut vs, mut ps, mut form, mut list, mut look, mut soft, mut mix, mut flat) = (None, None, None, None, None, None, None, None);
            d.CreateVertexShader(code_v, None, Some(&mut vs))?;
            d.CreatePixelShader(code_p, None, Some(&mut ps))?;
            let part = |name, n, format, at| D3D11_INPUT_ELEMENT_DESC { SemanticName: name, SemanticIndex: n, Format: format, InputSlot: 0, AlignedByteOffset: at, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, InstanceDataStepRate: 0 };
            let parts = [part(s!("POSITION"), 0, DXGI_FORMAT_R32G32_FLOAT, 0), part(s!("TEXCOORD"), 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 8), part(s!("TEXCOORD"), 1, DXGI_FORMAT_R32_FLOAT, 24)];
            d.CreateInputLayout(&parts, code_v, Some(&mut form))?;
            let room = |bytes: usize, kind: D3D11_BIND_FLAG| D3D11_BUFFER_DESC { ByteWidth: bytes as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: kind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
            d.CreateBuffer(&room(VERTICES * size_of::<Point>(), D3D11_BIND_VERTEX_BUFFER), None, Some(&mut list))?;
            d.CreateBuffer(&room(size_of::<Look>(), D3D11_BIND_CONSTANT_BUFFER), None, Some(&mut look))?;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            d.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_ANISOTROPIC, AddressU: clamp, AddressV: clamp, AddressW: clamp, MaxAnisotropy: 8, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut soft))?;
            let mut b = D3D11_BLEND_DESC::default();
            b.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            d.CreateBlendState(&b, Some(&mut mix))?;
            d.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ..Default::default() }, Some(&mut flat))?;
            let e = || windows::core::Error::from(E_FAIL);
            let mut m = Mesh {
                show,
                size,
                #[cfg(test)]
                leaf: None,
                view: None,
                vs: vs.ok_or_else(e)?,
                ps: ps.ok_or_else(e)?,
                form: form.ok_or_else(e)?,
                list: list.ok_or_else(e)?,
                look: look.ok_or_else(e)?,
                geometry: Cell::new(None),
                uploaded_look: Cell::new(None),
                #[cfg(test)]
                uploads: Cell::new([0; 2]),
                soft: soft.ok_or_else(e)?,
                mix: mix.ok_or_else(e)?,
                flat: flat.ok_or_else(e)?,
                pic: None,
                gpu,
            };
            m.sheet()?;
            Ok(m)
        }
    }

    fn sheet(&mut self) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = match &self.show {
                Some(s) => s.swap.GetBuffer(0)?,
                #[cfg(test)]
                None => {
                    let want = D3D11_TEXTURE2D_DESC { Width: self.size.0, Height: self.size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
                    self.gpu.d.CreateTexture2D(&want, None, Some(&mut self.leaf))?;
                    self.leaf.clone().ok_or(E_FAIL)?
                }
                #[cfg(not(test))]
                None => return Err(E_FAIL.into()),
            };
            let mut view = None;
            self.gpu.d.CreateRenderTargetView(&back, None, Some(&mut view))?;
            self.view = view;
            Ok(())
        }
    }

    /// Ждёт, пока экран примет следующий кадр. Зовут до расчётов: тогда на экране самое свежее место.
    pub fn wait(&self) {
        self.show.iter().for_each(Show::wait);
    }

    /// Лист другого размера.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size != self.size {
            self.view = None;
            if let Some(s) = &self.show {
                let _hold = self.gpu.hold();
                unsafe { s.swap.ResizeBuffers(0, size.0.max(1), size.1.max(1), DXGI_FORMAT_UNKNOWN, FLAGS)? };
            }
            self.size = size;
            self.sheet()?;
        }
        Ok(())
    }

    /// Запомнить картинку окна вместе с уменьшенными копиями: без них у значка она рябила бы.
    pub fn take(&mut self, from: &ID3D11Texture2D, size: (u32, u32)) -> Result<()> {
        unsafe {
            if self.pic.as_ref().is_none_or(|p| p.2 != size) {
                self.pic = None;
                let want = D3D11_TEXTURE2D_DESC {
                    Width: size.0,
                    Height: size.1,
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                    ..Default::default()
                };
                let (mut t, mut v) = (None, None);
                self.gpu.d.CreateTexture2D(&want, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.ok_or(E_FAIL)?;
                self.gpu.d.CreateShaderResourceView(&t, None, Some(&mut v))?;
                self.pic = Some((t, v.ok_or(E_FAIL)?, size));
            }
            let Some((t, v, _)) = &self.pic else { return Err(E_FAIL.into()) };
            let part = D3D11_BOX { left: 0, top: 0, front: 0, right: size.0, bottom: size.1, back: 1 };
            let _turn = self.gpu.turn();
            self.gpu.c.CopySubresourceRegion(t, 0, 0, 0, 0, from, 0, Some(&part));
            self.gpu.c.GenerateMips(v);
            Ok(())
        }
    }

    /// Отдать картинку и видеопамять.
    pub fn forget(&mut self) {
        self.pic = None;
        let hold = self.gpu.hold();
        unsafe { self.gpu.c.Flush() };
        drop(hold);
        // запасы общей видеокарты нужны соседям, о них решает она сама
        if let Some((.., card)) = &self.gpu.all {
            card.trim();
        } else if let Ok(d) = self.gpu.d.cast::<IDXGIDevice3>() {
            unsafe { d.Trim() };
        }
    }

    fn fill<T: Copy>(&self, to: &ID3D11Buffer, from: &[T]) -> Result<()> {
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.gpu.c.Map(to, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
            std::ptr::copy_nonoverlapping(from.as_ptr(), m.pData as *mut T, from.len());
            self.gpu.c.Unmap(to, 0);
            Ok(())
        }
    }

    /// Кадр: `t` от 0 (окно на месте) до 1 (всё в значке). `k`: масштаб экрана. `shade`: с тенью; пока картинка лежит под самим окном, тень у него своя.
    pub fn draw(&self, win: Spot, to: Spot, t: f32, fade: f32, k: f32, shade: bool) -> Result<()> {
        let Some((_, pic, _)) = &self.pic else { return Err(E_FAIL.into()) };
        let key = (win, to, t);
        let changed = (self.geometry.get() != Some(key)).then(|| points(win, to, t));
        self.wait();
        let _turn = self.gpu.turn();
        if let Some(all) = changed {
            debug_assert_eq!(all.len(), VERTICES);
            self.geometry.set(None);
            self.fill(&self.list, &all)?;
            self.geometry.set(Some(key));
            #[cfg(test)]
            { let mut n = self.uploads.get(); n[0] += 1; self.uploads.set(n); }
        }
        let calm = 1.0 - ease(t / 0.35);
        let look = Look { size: [self.size.0 as f32, self.size.1 as f32], shade: if shade { 0.26 } else { 0.0 }, fade, round: 0.0, blur: (5.0 + 11.0 * calm) * k, none: [0.0; 2] };
        let values = [look.size[0], look.size[1], look.shade, look.fade, look.round, look.blur, look.none[0], look.none[1]];
        if self.uploaded_look.get() != Some(values) {
            self.uploaded_look.set(None);
            self.fill(&self.look, &values)?;
            self.uploaded_look.set(Some(values));
            #[cfg(test)]
            { let mut n = self.uploads.get(); n[1] += 1; self.uploads.set(n); }
        }
        unsafe {
            let c = &self.gpu.c;
            let view = self.view.as_ref().ok_or(E_FAIL)?;
            c.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            c.ClearRenderTargetView(view, &[0.0; 4]);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: self.size.0 as f32, Height: self.size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.RSSetState(&self.flat);
            c.OMSetBlendState(&self.mix, None, u32::MAX);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.IASetInputLayout(&self.form);
            c.IASetVertexBuffers(0, 1, Some(&Some(self.list.clone())), Some(&(size_of::<Point>() as u32)), Some(&0));
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.look.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.look.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.soft.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(pic.clone())]));
            c.Draw(VERTICES as u32, 0);
            // экрана уже дождались, поэтому показ не ждёт ничего
            let done = self.show.as_ref().map_or(Ok(()), Show::present);
            c.ClearState(); // иначе картинка окна и лист остались бы за нами
            done
        }
    }
}

#[cfg(test)]
mod ready_probe;

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: Spot = Spot { l: 200.0, t: 100.0, r: 1200.0, b: 800.0 };
    const TO: Spot = Spot { l: 900.0, t: 1000.0, r: 944.0, b: 1010.0 };

    #[test]
    fn whole_at_ends() {
        let ends = |t: f32| {
            let (top, low, bend) = pull(WIN, TO, t);
            (top, low, edges(WIN, TO, bend, top), edges(WIN, TO, bend, low))
        };
        assert_eq!(ends(0.0), (100.0, 800.0, (200.0, 1200.0), (200.0, 1200.0)));
        let (top, low, a, b) = ends(1.0);
        assert!((top - 1000.0).abs() < 0.01 && (low - 1010.0).abs() < 0.01);
        assert!((a.0 - 900.0).abs() < 0.01 && (a.1 - 944.0).abs() < 0.01 && a == b);
    }

    #[test]
    fn vertex_count_matches_buffer() {
        for t in [0.0, 0.15, 0.5, 0.98, 1.0] {
            assert_eq!(points(WIN, TO, t).len(), VERTICES);
        }
    }

    #[test]
    fn cached_buffers_match_full_uploads() {
        let _card = Card::wake().unwrap();
        let mut m = Mesh::ready(None, (320, 240), Gpu::wake().unwrap()).unwrap();
        let texture = |color: [u8; 4]| {
            let dots = [color; 100 * 80];
            let desc = D3D11_TEXTURE2D_DESC {
                Width: 100, Height: 80, MipLevels: 1, ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA { pSysMem: dots.as_ptr() as _, SysMemPitch: 400, SysMemSlicePitch: 0 };
            let mut pic = None;
            unsafe { m.gpu.d.CreateTexture2D(&desc, Some(&data), Some(&mut pic)).unwrap() };
            pic.unwrap()
        };
        let pics = [texture([40, 90, 200, 255]), texture([220, 200, 30, 255])];
        let win = Spot { l: 110.0, t: 20.0, r: 210.0, b: 100.0 };
        let to = Spot { l: 60.0, t: 220.0, r: 90.0, b: 228.0 };
        let mut check = |size, src: usize, w, dst, t, fade, k, shade| {
            m.resize(size).unwrap();
            m.take(&pics[src], (100, 80)).unwrap();
            let render = || {
                m.draw(w, dst, t, fade, k, shade).unwrap();
                let _hold = m.gpu.hold();
                super::super::lens::read(&m.gpu.d, m.leaf.as_ref().unwrap()).unwrap().0
            };
            let cached = render();
            assert_eq!(m.geometry.get(), Some((w, dst, t)));
            assert!(m.uploaded_look.get().is_some());
            m.geometry.set(None);
            m.uploaded_look.set(None);
            assert!(cached == render(), "кадр отличается при повторной загрузке буферов");
            cached
        };
        let size = (320, 240);
        let first = check(size, 0, win, to, 0.0, 1.0, 1.0, false);
        assert!(first.iter().any(|&c| c != 0));
        assert!(first == check(size, 0, win, to, 0.0, 1.0, 1.0, false));
        assert!(first != check(size, 1, win, to, 0.0, 1.0, 1.0, false));
        for t in [0.15, 0.4, 0.75, 1.0, 0.5] {
            check(size, 1, win, to, t, 1.0, 1.0, false);
        }
        let moved = Spot { l: 90.0, ..win };
        let dest = Spot { r: 120.0, ..to };
        check(size, 1, moved, to, 0.5, 1.0, 1.0, false);
        check(size, 1, moved, dest, 0.5, 1.0, 1.0, false);
        check(size, 1, moved, dest, 0.5, 0.6, 1.0, false);
        check(size, 1, moved, dest, 0.5, 0.6, 1.5, false);
        check(size, 1, moved, dest, 0.5, 0.6, 1.5, true);
        check((384, 256), 1, moved, dest, 0.5, 0.6, 1.5, true);
    }

    /// Течёт на общей видеокарте, а рядом рисуют остальные окна: ни у кого картинка от этого не меняется.
    #[test]
    fn shares() {
        use crate::paint::{r, Paint, TEXT};
        let Ok(_dock) = Card::wake() else { return println!("Direct2D не ответил") };
        let flow = |gpu: Gpu| {
            let size = (320, 240);
            let mut m = Mesh::ready(None, size, gpu).unwrap();
            // картинка окна: полосы
            let dots: Vec<u8> = (0..100 * 80).flat_map(|n| if n / 100 % 16 < 8 { [40, 90, 200, 255] } else { [220, 200, 30, 255] }).collect();
            let desc = D3D11_TEXTURE2D_DESC { Width: 100, Height: 80, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            let mut pic = None;
            unsafe { m.gpu.d.CreateTexture2D(&desc, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: dots.as_ptr() as _, SysMemPitch: 400, SysMemSlicePitch: 0 }), Some(&mut pic)).unwrap() };
            (0..30).map(|n| {
                m.take(pic.as_ref().unwrap(), (100, 80)).unwrap();
                m.draw(Spot { l: 110.0, t: 20.0, r: 210.0, b: 100.0 }, Spot { l: 60.0, t: 220.0, r: 90.0, b: 228.0 }, n as f32 / 29.0, 1.0, 1.0, true).unwrap();
                let _hold = m.gpu.hold();
                super::super::lens::read(&m.gpu.d, m.leaf.as_ref().unwrap()).unwrap().0
            }).collect::<Vec<_>>()
        };
        let paint = || {
            let mut p = Paint::off((160.0, 90.0), 1.5).unwrap();
            (0..60).map(|n| {
                p.begin();
                p.fill(r(0.0, 0.0, 160.0, 90.0), 0.0, 0x203040ff);
                p.cast(r(20.0 + n as f32, 20.0, 40.0, 30.0), 8.0, 4.0, 0.5);
                p.mist(0, r(80.0, 10.0, 60.0, 30.0), 3.0, |p| p.fill(r(90.0, 16.0, 30.0, 14.0), 4.0, 0xffffffff));
                p.text("Окно", TEXT, r(10.0, 60.0, 100.0, 20.0), 0xffffffff);
                p.end().unwrap();
                p.dots()
            }).collect::<Vec<_>>()
        };
        let gpu = || Gpu::wake().unwrap();
        assert!(gpu().all.is_some(), "видеокарта общая");
        let (alone, quiet) = (flow(gpu()), paint());
        assert!(alone[0] != alone[29] && alone[0].iter().any(|c| *c > 100), "картинка есть и движется");
        std::thread::scope(|s| {
            let near: Vec<_> = (0..2).map(|_| s.spawn(paint)).collect();
            for _ in 0..3 {
                assert!(flow(gpu()) == alone, "рядом с другими окнами картинка другая");
            }
            near.into_iter().for_each(|t| assert!(t.join().unwrap() == quiet, "соседнее окно нарисовало другое"));
        });
        // настройки чужие не остались: Direct2D рисует как рисовал
        assert!(paint() == quiet);
    }

    /// Верх не обгоняет низ, а края не перекрещиваются: иначе картинка вывернулась бы.
    #[test]
    fn never_folds() {
        // обычное окно, окно до самого низа экрана (док прячется), окно правее значка
        for win in [WIN, Spot { b: 1080.0, ..WIN }, Spot { l: 1300.0, r: 1900.0, ..WIN }] {
            let mut was = f32::MIN;
            for i in 0..=400 {
                let t = i as f32 / 400.0;
                let (top, low, bend) = pull(win, TO, t);
                assert!(low > top, "{t}: {top} {low}");
                assert!(top >= was - 0.001, "верх идёт только вниз");
                was = top;
                for y in 0..=20 {
                    let (l, r) = edges(win, TO, bend, top + (low - top) * y as f32 / 20.0);
                    assert!(r - l >= 43.9, "{t}: {l} {r}");
                }
            }
        }
    }
}

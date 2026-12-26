//! Картинка окна на гибкой сетке: края сужаются к значку, окно стекает по этой воронке.
//! Считает видеокарта, края сглажены, уменьшенная картинка не рябит.
use windows::core::{s, Interface, Result};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, D3D_DRIVER_TYPE_HARDWARE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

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
    let mut all = Vec::with_capacity(ROWS * 2 + 6);
    all.extend(row(top - PAD, 0.0));
    for i in 0..=ROWS {
        let v = i as f32 / ROWS as f32;
        all.extend(row(top + (low - top) * v, v));
    }
    all.extend(row(low + PAD, 1.0));
    all
}

pub struct Mesh {
    pub d: ID3D11Device,
    c: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    _screen: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
    size: (u32, u32),
    view: Option<ID3D11RenderTargetView>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    form: ID3D11InputLayout,
    list: ID3D11Buffer,
    look: ID3D11Buffer,
    soft: ID3D11SamplerState,
    mix: ID3D11BlendState,
    flat: ID3D11RasterizerState,
    pic: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, (u32, u32))>,
}

pub fn card() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut d, mut c) = (None, None);
    // без видеокарты такое не потянуть: пусть сворачивает сама Windows
    unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))? };
    Ok((d.ok_or(E_FAIL)?, c.ok_or(E_FAIL)?))
}

impl Mesh {
    pub fn new(h: HWND, size: (u32, u32), card: (ID3D11Device, ID3D11DeviceContext)) -> Result<Mesh> {
        unsafe {
            let (d, c) = card;
            let dxgi: IDXGIDevice1 = d.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let want = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1),
                Height: size.1.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&d, &want, None)?;
            let screen: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = screen.CreateTargetForHwnd(h, true)?;
            let visual = screen.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            screen.Commit()?;

            let (code_v, code_p) = (include_bytes!("vs.cso"), include_bytes!("ps.cso"));
            let (mut vs, mut ps, mut form, mut list, mut look, mut soft, mut mix, mut flat) = (None, None, None, None, None, None, None, None);
            d.CreateVertexShader(code_v, None, Some(&mut vs))?;
            d.CreatePixelShader(code_p, None, Some(&mut ps))?;
            let part = |name, n, format, at| D3D11_INPUT_ELEMENT_DESC { SemanticName: name, SemanticIndex: n, Format: format, InputSlot: 0, AlignedByteOffset: at, InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA, InstanceDataStepRate: 0 };
            let parts = [part(s!("POSITION"), 0, DXGI_FORMAT_R32G32_FLOAT, 0), part(s!("TEXCOORD"), 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 8), part(s!("TEXCOORD"), 1, DXGI_FORMAT_R32_FLOAT, 24)];
            d.CreateInputLayout(&parts, code_v, Some(&mut form))?;
            let room = |bytes: usize, kind: D3D11_BIND_FLAG| D3D11_BUFFER_DESC { ByteWidth: bytes as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: kind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
            d.CreateBuffer(&room((ROWS * 2 + 6) * size_of::<Point>(), D3D11_BIND_VERTEX_BUFFER), None, Some(&mut list))?;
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
                swap,
                _screen: (screen, target, visual),
                size,
                view: None,
                vs: vs.ok_or_else(e)?,
                ps: ps.ok_or_else(e)?,
                form: form.ok_or_else(e)?,
                list: list.ok_or_else(e)?,
                look: look.ok_or_else(e)?,
                soft: soft.ok_or_else(e)?,
                mix: mix.ok_or_else(e)?,
                flat: flat.ok_or_else(e)?,
                pic: None,
                d,
                c,
            };
            m.sheet()?;
            Ok(m)
        }
    }

    fn sheet(&mut self) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let mut view = None;
            self.d.CreateRenderTargetView(&back, None, Some(&mut view))?;
            self.view = view;
            Ok(())
        }
    }

    /// Лист другого размера.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size != self.size {
            self.view = None;
            unsafe {
                self.c.ClearState();
                self.swap.ResizeBuffers(0, size.0.max(1), size.1.max(1), DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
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
                self.d.CreateTexture2D(&want, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.ok_or(E_FAIL)?;
                self.d.CreateShaderResourceView(&t, None, Some(&mut v))?;
                self.pic = Some((t, v.ok_or(E_FAIL)?, size));
            }
            let Some((t, v, _)) = &self.pic else { return Err(E_FAIL.into()) };
            let part = D3D11_BOX { left: 0, top: 0, front: 0, right: size.0, bottom: size.1, back: 1 };
            self.c.CopySubresourceRegion(t, 0, 0, 0, 0, from, 0, Some(&part));
            self.c.GenerateMips(v);
            Ok(())
        }
    }

    /// Отдать картинку и видеопамять.
    pub fn forget(&mut self) {
        self.pic = None;
        unsafe {
            self.c.ClearState();
            self.c.Flush();
            if let Ok(d) = self.d.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    fn fill<T: Copy>(&self, to: &ID3D11Buffer, from: &[T]) -> Result<()> {
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.c.Map(to, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
            std::ptr::copy_nonoverlapping(from.as_ptr(), m.pData as *mut T, from.len());
            self.c.Unmap(to, 0);
            Ok(())
        }
    }

    /// Кадр: `t` от 0 (окно на месте) до 1 (всё в значке). `k`: масштаб экрана. `shade`: с тенью; пока картинка лежит под самим окном, тень у него своя.
    pub fn draw(&self, win: Spot, to: Spot, t: f32, fade: f32, k: f32, shade: bool) -> Result<()> {
        let Some((_, pic, _)) = &self.pic else { return Err(E_FAIL.into()) };
        let all = points(win, to, t);
        self.fill(&self.list, &all)?;
        let calm = 1.0 - ease(t / 0.35);
        let look = Look { size: [self.size.0 as f32, self.size.1 as f32], shade: if shade { 0.26 } else { 0.0 }, fade, round: 0.0, blur: (5.0 + 11.0 * calm) * k, none: [0.0; 2] };
        self.fill(&self.look, &[look.size[0], look.size[1], look.shade, look.fade, look.round, look.blur, look.none[0], look.none[1]])?;
        unsafe {
            let c = &self.c;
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
            c.Draw(all.len() as u32, 0);
            self.swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
}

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

//! Стекло: размытый фон под островком. Размывает его сама Windows, мы только говорим ей форму.
use super::{draw::Ears, Isle, TOP};
use crate::paint::{r, Paint, C, R};
use std::cell::OnceCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{h, implement, w, IInspectable, Interface, Ref, Result, BOOL, GUID, HSTRING, PCWSTR};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{E_BOUNDS, E_NOTIMPL, HWND};
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1GammaTransfer, CLSID_D2D1Saturation, ID2D1Factory, ID2D1Geometry};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionBrush, CompositionEffectSourceParameter, CompositionGeometricClip, CompositionPath, CompositionRoundedRectangleGeometry, Compositor, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

thread_local! {
    /// Очередь, через которую стекло меняет форму: одна на поток и на всю его жизнь.
    static QUEUE: OnceCell<Option<DispatcherQueueController>> = const { OnceCell::new() };
}

/// Такого стекла в этой Windows нет: второй раз не пробуем.
static NONE: AtomicBool = AtomicBool::new(false);

/// Стекло возможно, и человек не выключал прозрачность в настройках Windows.
pub fn allowed() -> bool {
    if NONE.load(Ordering::Relaxed) {
        return false;
    }
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n));
    }
    v != 0
}

/// Дужка выреза в виде, который понимает Windows.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Shape(ID2D1Geometry);

impl IGeometrySource2D_Impl for Shape_Impl {}
impl IGeometrySource2DInterop_Impl for Shape_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

/// Обработка цвета под стеклом: какая, с какими числами и над чем.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Filter {
    id: GUID,
    props: Vec<IInspectable>,
    from: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for Filter_Impl {}
impl IGraphicsEffect_Impl for Filter_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Filter_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.props.len() as u32)
    }
    fn GetProperty(&self, n: u32) -> Result<IPropertyValue> {
        self.props.get(n as usize).ok_or(E_BOUNDS)?.cast()
    }
    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.from.clone())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Насколько цвета под стеклом ярче обычных.
const RICH: f32 = 2.0;
/// Во что превращается белое: светлее надписи уже не читаются. Тёмное при этом темнеет меньше.
const CAP: f32 = 0.34;
const LIFT: f32 = 0.6;

/// Размытый фон с нашей обработкой.
fn brush(c: &Compositor) -> Result<CompositionBrush> {
    let num = PropertyValue::CreateSingle;
    let rich: IGraphicsEffectSource = Filter { id: CLSID_D2D1Saturation, props: vec![num(RICH)?], from: CompositionEffectSourceParameter::Create(h!("back"))?.cast()? }.into();
    let mut props = Vec::new();
    for n in 0..4 {
        // прозрачность не трогаем
        let (cap, lift) = if n < 3 { (CAP, LIFT) } else { (1.0, 1.0) };
        props.extend([num(cap)?, num(lift)?, num(0.0)?, PropertyValue::CreateBoolean(n == 3)?]);
    }
    props.push(PropertyValue::CreateBoolean(true)?);
    let dim: IGraphicsEffect = Filter { id: CLSID_D2D1GammaTransfer, props, from: rich }.into();
    let made = c.CreateEffectFactory(&dim)?.CreateBrush()?;
    made.SetSourceParameter(h!("back"), &c.CreateHostBackdropBrush()?)?;
    made.cast()
}

/// Кусок стекла с круглыми углами.
struct Pane {
    v: SpriteVisual,
    g: CompositionRoundedRectangleGeometry,
    was: Option<(R, (f32, f32), f32)>,
}

impl Pane {
    fn new(c: &Compositor, brush: &CompositionBrush) -> Result<Pane> {
        let (v, g) = (c.CreateSpriteVisual()?, c.CreateRoundedRectangleGeometry()?);
        v.SetBrush(brush)?;
        v.SetClip(&c.CreateGeometricClipWithGeometry(&g)?)?;
        Ok(Pane { v, g, was: None })
    }

    /// Место в точках экрана. То же самое второй раз Windows не говорим.
    fn fit(&mut self, a: R, round: (f32, f32), seen: f32) -> Result<()> {
        if self.was == Some((a, round, seen)) {
            return Ok(());
        }
        let size = Vector2 { X: a.w.max(0.0), Y: a.h.max(0.0) };
        self.v.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        self.v.SetSize(size)?;
        self.g.SetSize(size)?;
        if self.was.is_none_or(|w| w.1 != round) {
            self.g.SetCornerRadius(Vector2 { X: round.0, Y: round.1 })?;
        }
        if self.was.is_none_or(|w| w.2 != seen) {
            self.v.SetOpacity(seen)?;
        }
        self.was = Some((a, round, seen));
        Ok(())
    }
}

/// Дужка у края экрана: левая или правая.
struct Ear {
    v: SpriteVisual,
    clip: CompositionGeometricClip,
    was: (f32, f32, f32, f32),
}

/// Сторона дужки, в которой нарисован её путь.
const UNIT: f32 = 100.0;

pub struct Frost {
    _target: DesktopWindowTarget,
    body: Pane,
    sat: Pane,
    ears: [Ear; 2],
}

impl Frost {
    pub fn new(h: HWND, p: &Paint) -> Result<Frost> {
        unsafe {
            let how = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
            QUEUE.with(|q| q.get_or_init(|| CreateDispatcherQueueController(how).ok()).is_some());
            // до Windows 11 такого стекла нет: здесь и остановимся
            let on = BOOL(1);
            DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4)?;
            let c = Compositor::new()?;
            // под нашим рисунком: он лежит в верхнем слое того же окна
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
            let all = c.CreateContainerVisual()?;
            target.SetRoot(&all)?;
            let brush = brush(&c)?;
            let (body, sat) = (Pane::new(&c, &brush)?, Pane::new(&c, &brush)?);
            let ear = |right: bool| -> Result<Ear> {
                let v = c.CreateSpriteVisual()?;
                v.SetBrush(&brush)?;
                let g: ID2D1Geometry = p.path(&Ears::unit(UNIT, right)).ok_or(E_NOTIMPL)?.cast()?;
                let source: IGeometrySource2D = Shape(g).into();
                let clip = c.CreateGeometricClipWithGeometry(&c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)?)?;
                v.SetClip(&clip)?;
                Ok(Ear { v, clip, was: (0.0, 0.0, 0.0, 1.0) })
            };
            let ears = [ear(false)?, ear(true)?];
            let list = all.Children()?;
            for v in [&sat.v, &body.v, &ears[0].v, &ears[1].v] {
                list.InsertAtTop(v)?;
            }
            Ok(Frost { _target: target, body, sat, ears })
        }
    }

    /// `x`: где у дужек прямая сторона, `y`: край экрана, `s`: сторона, `seen`: видимость.
    fn listen(&mut self, x: [f32; 2], y: f32, s: f32, seen: f32) -> Result<()> {
        for (n, e) in self.ears.iter_mut().enumerate() {
            let left = if n == 0 { x[0] - s } else { x[1] };
            if e.was != (left, y, s, seen) {
                e.v.SetOffset(Vector3 { X: left, Y: y, Z: 0.0 })?;
                e.v.SetSize(Vector2 { X: s, Y: s })?;
                e.clip.SetScale(Vector2 { X: s / UNIT, Y: s / UNIT })?;
                e.v.SetOpacity(seen)?;
                e.was = (left, y, s, seen);
            }
        }
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub fn report(&self) -> serde_json::Value {
        let one = |p: &Pane| p.was.map(|(a, k, s)| [a.x, a.y, a.w, a.h, k.0, k.1, s]);
        serde_json::json!({"body": one(&self.body), "sat": one(&self.sat), "ears": self.ears.each_ref().map(|e| e.was)})
    }
}

impl Isle {
    /// Цвет островка: над стеклом его почти не видно.
    pub(super) fn skin(&self) -> C {
        const FULL: u32 = 255 - 0xbd;
        const THIN: u32 = 255 - 0x1c;
        match self.look.bg & 255 {
            a if self.frost.is_some() => self.look.bg & !255 | 255 - ((255 - a) * THIN / FULL).min(THIN),
            _ => self.look.bg,
        }
    }

    /// Тонкая кайма по краю: у стекла она ярче, как блик.
    pub(super) fn rim(&self) -> C {
        if self.frost.is_some() { 0xffffff33 } else { 0xffffff17 }
    }

    /// Стекло повторяет форму островка. `a` капсула, `s` сторона дужек, `k` сжатие под нажатием, `up` подъём к краю экрана,
    /// `veil`: видна ли сама капсула.
    pub(super) fn frosted(&mut self, p: &Paint, a: R, round: f32, s: f32, k: f32, up: f32, veil: f32) {
        // непрозрачному островку стекло не нужно
        if self.look.bg & 255 == 255 || p.plain || self.clear {
            self.frost = None;
            return;
        }
        if self.frost.is_none() {
            match Frost::new(self.h, p) {
                Ok(f) => self.frost = Some(f),
                Err(e) => {
                    crate::log::note(format!("стекла не будет, код {:08X}", e.code().0));
                    NONE.store(true, Ordering::Relaxed);
                    self.clear = true;
                    return;
                }
            }
        }
        let (z, mid, right) = (p.scale, super::STAGE.0 / 2.0, a.right());
        let (x, y) = (|x: f32| (mid + (x - mid) * k) * z, |y: f32| (TOP + (y - TOP) * k - up) * z);
        let veil = if veil > 0.004 { veil } else { 0.0 };
        let body = r(x(a.x), y(a.y), a.w * k * z, a.h * k * z);
        let (c, big, long, seen) = self.sat_shape(right);
        let (rx, ry) = (17.0 * big * (1.0 + long) * z, 17.0 * big * (1.0 - long) * z);
        let sat = r(c.0 * z - rx, (c.1 - up) * z - ry, rx * 2.0, ry * 2.0);
        let Some(f) = &mut self.frost else { return };
        let q = round * k * z;
        let _ = f.body.fit(body, (q, q), veil).and_then(|_| f.sat.fit(sat, (rx, ry), seen)).and_then(|_| f.listen([x(a.x), x(right)], y(up), s * k * z, veil));
    }
}

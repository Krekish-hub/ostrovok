//! Музыка: вид при наведении, страница, перелёт обложки между видами.
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct Tune {}

impl Isle {
    /// Сообщение `media`. Зовётся после `music`, где уже обновлены `media`, `playing`, `alive`.
    pub(super) fn tune_heard(&mut self, _v: &Value) {}

    pub(super) fn tune_due(&mut self, _n: u8) {}

    pub(super) fn tune_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn tune_click(&mut self, _k: Key) {}

    pub(super) fn tune_slid(&mut self, _k: Key, _x: f32, _done: bool) {}

    /// Пауза и снова: отвечаем сразу, не дожидаясь плеера.
    pub(super) fn toggle(&mut self) {
        self.ask(json!({"t": "media", "do": "toggle"}));
    }

    /// Плеер прислал обложку, разобранную в чужом потоке.
    pub(super) fn dressed(&mut self, c: Option<Cover>) {
        self.cover = c;
        self.live = true;
    }

    /// Свет за музыкой, цветом обложки.
    pub(super) fn tune_glow(&self) -> Option<C> {
        None
    }

    /// Зовётся в конце `go`: сцена, вкладка и размер уже новые. Отсюда начинается перелёт обложки.
    pub(super) fn tune_scene(&mut self) {}

    /// Поверх всех видов: обложка в полёте.
    pub(super) fn tune_over(&mut self, _p: &mut Paint) {}

    /// Место питомца в виде «музыка при наведении»: от середины островка, от его верха, размер.
    pub(super) fn track_nest(&mut self) -> Option<(f32, f32, f32)> {
        None
    }

    pub(super) fn track_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn music_page(&mut self, _p: &mut Paint, _a: R) {}
}

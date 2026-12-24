//! Страница питомца: лужайка, угощение, мяч, наряды. Здесь же его носят мышью.
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct Yard {}

impl Isle {
    pub(super) fn yard_due(&mut self, _n: u8) {}

    pub(super) fn yard_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn yard_click(&mut self, _k: Key) {}
    pub(super) fn yard_scroll(&mut self, _k: Key, _d: f32) {}

    /// Место питомца на лужайке: от середины островка, от его верха, размер.
    pub(super) fn yard_nest(&self) -> (f32, f32, f32) {
        (0.0, 80.0, 64.0)
    }

    /// Питомца тянут мышью в раскрытом островке, `at` в точках сцены. Зовётся с первого движения.
    pub(super) fn yard_carry(&mut self, _at: (f32, f32)) {}
    /// Отпустили. true: его и правда несли, щелчком это не считать.
    pub(super) fn yard_put(&mut self) -> bool {
        false
    }
    /// Его держат на весу: место на островке ему сейчас не нужно.
    pub(super) fn yard_holds(&self) -> bool {
        false
    }
    /// Курсор ушёл или мышь забрали: отпустить.
    pub(super) fn yard_let_go(&mut self) {}

    /// Поверх питомца: угощение и мяч.
    pub(super) fn yard_over(&mut self, _p: &mut Paint) {}

    pub(super) fn pet_page(&mut self, _p: &mut Paint, _a: R) {}
}

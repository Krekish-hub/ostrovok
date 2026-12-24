//! «Обзор» и таймер.
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct House {}

impl Isle {
    pub(super) fn home_due(&mut self, _n: u8) {}

    pub(super) fn home_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn home_click(&mut self, _k: Key) {}

    /// Место питомца в «Обзоре»: от середины островка, от его верха, размер.
    pub(super) fn home_nest(&mut self) -> Option<(f32, f32, f32)> {
        self.nav_nest()
    }

    /// Таймер дошёл до конца.
    pub(super) fn rang(&mut self) {
        self.popup(Done, 0.0);
    }

    pub(super) fn home_page(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn timer_page(&mut self, _p: &mut Paint, _a: R) {}
}

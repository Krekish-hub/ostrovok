//! Настройки, вид островка, живые обои, нижняя панель, кружки.
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct Options {
    /// Островок запускается вместе с Windows.
    pub auto: bool,
}

impl Isle {
    /// Сообщение `autostart`.
    pub(super) fn options_heard(&mut self, v: &Value) {
        self.opts.auto = v["on"] == true;
    }

    pub(super) fn options_due(&mut self, _n: u8) {}

    pub(super) fn options_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn options_click(&mut self, _k: Key) {}
    pub(super) fn options_scroll(&mut self, _k: Key, _d: f32) {}

    pub(super) fn settings_page(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn look_page(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn wall_page(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn dock_page(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn rings_page(&mut self, _p: &mut Paint, _a: R) {}
}

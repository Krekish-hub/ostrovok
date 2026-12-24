//! Плашки: уведомление, питание, устройства, обновление, конец таймера. Здесь же страница уведомлений и вид «Положить на полку».
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct Pops {}

impl Isle {
    /// Сообщения `note`, `access`, `device`, `charge`, `mouse`, `update`, `version`.
    pub(super) fn pops_heard(&mut self, _v: &Value) {}

    /// Пришли новые показания питания; `was`: прошлые.
    pub(super) fn power_told(&mut self, _was: &Value) {}

    pub(super) fn pops_due(&mut self, _n: u8) {}

    pub(super) fn pops_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn pops_click(&mut self, _k: Key) {}

    /// Цвет света под плашкой устройства.
    pub(super) fn device_glow(&self) -> C {
        0x6ea8ff26
    }

    pub(super) fn note_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn power_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn device_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn update_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn done_view(&mut self, _p: &mut Paint, _a: R) {}
    pub(super) fn drop_view(&mut self, _p: &mut Paint, _a: R) {}

    /// Сколько уведомлений в списке; сколько ещё не видели (в шапке).
    pub(super) fn notes_count(&self) -> usize {
        0
    }
    pub(super) fn notes_new(&self) -> usize {
        0
    }
    /// Открыли страницу уведомлений.
    pub(super) fn notes_seen(&mut self) {}
    pub(super) fn notes_page(&mut self, _p: &mut Paint, _a: R) {}
}

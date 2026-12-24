//! Полка: файлы, которые положили на островок.
use super::*;
use crate::paint::R;

#[derive(Default)]
pub struct Shelf {
    /// К островку несут файл.
    pub hint: bool,
    /// Файл уносят наружу: окно не должно заслонять то, что под ним.
    pub out: bool,
}

impl Isle {
    /// Настройка `files`: что лежало на полке.
    pub(super) fn shelf_kept(&mut self, _v: &Value) {}

    /// Сообщения `drop`, `file`, `gone`, `dragged`.
    pub(super) fn shelf_heard(&mut self, _v: &Value) {}

    /// Открыли полку: программа проверит, на месте ли файлы.
    pub(super) fn shelf_check(&mut self) {}

    /// Сколько файлов и сколько из них получается рядов по четыре.
    pub(super) fn shelf_count(&self) -> usize {
        0
    }
    pub(super) fn shelf_rows(&self) -> usize {
        self.shelf_count().div_ceil(4)
    }

    /// Номер 0: файл унесли, снова считаем, что курсор над островком.
    pub(super) fn shelf_due(&mut self, n: u8) {
        if n == 0 {
            self.hover(true);
        }
    }

    pub(super) fn shelf_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn shelf_click(&mut self, _k: Key) {}
    pub(super) fn shelf_carry(&mut self, _k: Key, _what: Carry, _at: (f32, f32)) {}
    pub(super) fn shelf_scroll(&mut self, _k: Key, _d: f32) {}

    pub(super) fn shelf_page(&mut self, _p: &mut Paint, _a: R) {}
}

//! «Пуск»: поиск, программы, открытые окна, питание.
use super::*;
use crate::paint::R;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

#[derive(Default)]
pub struct Launch {
    /// Клавиатура сейчас у «Пуска».
    pub held: bool,
}

impl Isle {
    /// Сообщения `hotkey`, `apps`, `icons`, `wins`, `nodock`, `stacks`, `pins`.
    pub(super) fn launch_heard(&mut self, _v: &Value) {}

    /// Зовётся в конце `go`: открыта ли страница «Пуска».
    pub(super) fn launch_scene(&mut self, _on: bool) {}

    pub(super) fn launch_held(&self) -> bool {
        self.launch.held
    }

    /// Курсор ушёл, а «Пуск» с клавиатурой остаётся: true.
    pub(super) fn launch_stays(&self) -> bool {
        self.launch.held
    }

    pub(super) fn launch_due(&mut self, _n: u8) {}

    pub(super) fn launch_step(&mut self, _dt: f32) -> bool {
        false
    }

    pub(super) fn launch_click(&mut self, _k: Key) {}
    /// Правая кнопка.
    pub(super) fn launch_second(&mut self, _k: Key) {}
    pub(super) fn launch_carry(&mut self, _k: Key, _what: Carry, _at: (f32, f32)) {}
    pub(super) fn launch_scroll(&mut self, _k: Key, _d: f32) {}

    /// Клавиатура приходит, только пока она у островка.
    pub(super) fn launch_key(&mut self, _vk: VIRTUAL_KEY, _ctrl: bool, _shift: bool) {}
    pub(super) fn launch_letter(&mut self, _c: u16) {}
    /// Клавиатуру забрало другое окно.
    pub(super) fn launch_blur(&mut self) {}

    pub(super) fn start_page(&mut self, _p: &mut Paint, _a: R) {}
}

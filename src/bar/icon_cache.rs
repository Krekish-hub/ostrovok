//! Храним обе исходные картинки на случай повторного открытия и смены видеокарты.
//! Лимиты касаются только тех программ, значок которых сейчас не нужен доку.
use super::{Icon, Pic, Pop, View, PROOF};
use std::collections::HashSet;

const MAX_COLD: usize = 64;
const MAX_BYTES: usize = 8 * 1024 * 1024;

fn bytes(icon: &Icon) -> usize {
    icon.pics.iter().map(|pic| pic.0.len()).sum()
}

impl View {
    pub(super) fn receive_icons(&mut self, list: Vec<(String, Vec<Pic>)>) {
        let fresh = !self.calm && self.recast.elapsed() < PROOF;
        for (key, pics) in list {
            // Программа могла закрыться ещё до ответа. Удалённый запрос не восстанавливаем.
            if pics.is_empty() || !self.asked.contains_key(&key) {
                continue;
            }
            let was = self.icons.get(&key).filter(|_| fresh).and_then(|i| i.bmp.last().cloned());
            self.icons.insert(key, Icon { pics, bmp: Vec::new(), was, seen: 0.0 });
        }
        self.trim_icons();
        self.live = true;
    }

    pub(super) fn trim_icons(&mut self) {
        if self.icons.is_empty() && self.asked.is_empty() && self.icon_cold.is_empty() {
            return;
        }
        // Уходящие элементы ещё рисуются. При отмене переноса вернутся прежние закрепления.
        let mut keep: HashSet<&str> = self.items.iter().map(|i| i.key.as_str()).collect();
        keep.extend(self.pins.iter().map(String::as_str));
        keep.extend(self.groups.values().flatten().map(String::as_str));
        if let Some(d) = &self.drag {
            keep.insert(&d.key);
            keep.extend(d.pins.iter().map(String::as_str));
        }
        if let Some(key) = &self.peek {
            keep.insert(key);
        }
        let peek = &self.leaf[Pop::Peek as usize];
        if peek.on || peek.k.x > 0.0 {
            keep.insert(&self.peek_was);
        }
        let menu = &self.leaf[Pop::Menu as usize];
        if menu.on || menu.k.x > 0.0 {
            keep.insert(&self.menu_key);
        }

        let mut cold = HashSet::new();
        let mut total = 0;
        for (key, icon) in &mut self.icons {
            if keep.contains(key.as_str()) {
                continue;
            }
            icon.bmp.clear();
            icon.was = None;
            cold.insert(key.as_str());
            total += bytes(icon);
        }
        // Сначала вытесняем тех, кто ушёл раньше. Повторное открытие снимает ключ с очереди.
        self.icon_cold.retain(|key| cold.remove(key.as_str()));
        self.icon_cold.extend(cold.into_iter().map(str::to_owned));
        while self.icon_cold.len() > MAX_COLD || total > MAX_BYTES {
            let Some(key) = self.icon_cold.pop_front() else { break };
            if let Some(icon) = self.icons.remove(&key) {
                total -= bytes(&icon);
            }
        }
        // Ушёл и значок, и запись о запросе. При следующем открытии gather снова попросит картинки.
        let icons = &self.icons;
        self.asked.retain(|key, _| keep.contains(key.as_str()) || icons.contains_key(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Drag, Glide, Spot};
    use serde_json::json;
    use std::sync::Arc;
    use windows::Win32::Foundation::HWND;

    fn view() -> View {
        let spot = Spot { x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, covered: false };
        let keep = json!({"pins":[],"look":{},"dock":{"stacks":[],"pour":false}});
        View::new(HWND::default(), spot, keep, Box::new(|_| {}), true)
    }

    fn pics(side: u32) -> Vec<Pic> {
        [side, side * 2].map(|n| Arc::new((vec![0; (4 * n * n) as usize], n, n))).into()
    }

    fn store(v: &mut View, key: &str, side: u32) {
        v.asked.insert(key.into(), [side, side * 2, 0]);
        v.receive_icons(vec![(key.into(), pics(side))]);
    }

    #[test]
    fn protects_active_fading_dragged_and_pinned_icons() {
        let mut v = view();
        v.names.insert("leaving".into(), "A".into());
        v.pins = vec!["leaving".into()];
        v.gather();
        v.pins = vec!["pin".into()];
        v.gather();
        assert!(v.items.iter().any(|i| i.key == "leaving" && i.gone));
        v.groups.insert("+group".into(), vec!["member".into()]);
        v.drag = Some(Drag { key: "drag".into(), x: 0.0, y: 0.0, moved: true, grab: 0.0, pins: vec!["saved".into()] });
        v.peek = Some("peek".into());
        v.peek_was = "peek".into();
        v.menu_key = "menu".into();
        v.leaf[Pop::Menu as usize].on = true;
        for key in ["leaving", "pin", "member", "drag", "saved", "peek", "menu"] {
            store(&mut v, key, 1);
        }
        assert!(v.icon_cold.is_empty());
        v.peek = None;
        for pop in [Pop::Peek, Pop::Menu] {
            let leaf = &mut v.leaf[pop as usize];
            leaf.on = false;
            leaf.k = Glide::at(0.5);
        }
        v.trim_icons();
        assert!(v.icon_cold.is_empty());
        assert_eq!(v.icons.len(), 7);
        v.leaf[Pop::Menu as usize].k = Glide::at(0.0);
        v.leaf[Pop::Peek as usize].k = Glide::at(0.0);
        v.trim_icons();
        assert_eq!(v.icon_cold.len(), 2);
    }

    #[test]
    fn eviction_allows_retry_but_reopen_reuses_both_sizes() {
        let mut v = view();
        v.names.insert("app".into(), "A".into());
        v.pins.push("app".into());
        v.gather();
        let sides = v.asked["app"];
        v.receive_icons(vec![("app".into(), pics(2))]);
        let saved = Arc::downgrade(&v.icons["app"].pics[1]);
        v.pins.clear();
        v.gather();
        v.items.retain(|i| !i.gone);
        v.trim_icons();
        assert_eq!(v.icon_cold.front().unwrap(), "app");
        v.pins.push("app".into());
        v.gather();
        assert!(v.icon_cold.is_empty());
        assert_eq!(v.asked["app"], sides);
        assert_eq!(v.icons["app"].pics.len(), 2);
        v.pins.clear();
        v.gather();
        v.items.retain(|i| !i.gone);
        v.trim_icons();
        for n in 0..MAX_COLD { store(&mut v, &format!("other{n}"), 1); }
        assert_eq!(v.icon_cold.len(), MAX_COLD);
        assert!(saved.upgrade().is_none() && !v.asked.contains_key("app"));
        v.pins.push("app".into());
        v.gather();
        assert_eq!(v.asked["app"], sides);
        assert!(!v.icons.contains_key("app"));
    }

    #[test]
    fn byte_budget_counts_both_sizes_only_when_inactive() {
        let mut v = view();
        v.pins.push("active".into());
        store(&mut v, "active", 512);
        store(&mut v, "first", 512);
        assert!(v.icons.contains_key("first"));
        store(&mut v, "second", 512);
        assert!(v.icons.contains_key("active") && v.icons.contains_key("second"));
        assert!(!v.icons.contains_key("first") && !v.asked.contains_key("first"));
        assert_eq!(v.icon_cold.len(), 1);
    }

    #[test]
    fn late_and_empty_replies_cannot_grow_the_cache() {
        let mut v = view();
        for n in 0..100 { v.asked.insert(format!("old{n}"), [1, 2, 0]); }
        v.receive_icons(vec![("old0".into(), Vec::new())]);
        assert!(v.asked.is_empty());
        v.receive_icons((0..100).map(|n| (format!("old{n}"), pics(1))).collect());
        assert!(v.icons.is_empty() && v.icon_cold.is_empty());
    }
}

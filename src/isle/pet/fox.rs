//! A short fox play-bow, only when asked to perform a trick.
//! Existing vector tail and face are reused; no autonomous animation or particles.
use super::*;

pub(super) struct Bow {
    next: bool,
    active: bool,
}

impl Default for Bow {
    fn default() -> Self {
        Self { next: true, active: false }
    }
}

impl Pet {
    pub(super) fn fox_reset(&mut self) {
        self.fox_stop();
        self.fox = Bow::default();
    }

    pub(super) fn fox_stop(&mut self) {
        if self.fox.active {
            self.jump = None;
            self.fox.active = false;
        }
    }

    pub(super) fn fox_clear(&mut self) {
        self.fox.active = false;
    }

    pub(super) fn fox_show(&mut self, now: f64) -> bool {
        if self.id != "fox" || !self.on || self.held || self.nap {
            return false;
        }
        let bow = self.fox.next;
        self.fox.next = !bow;
        if !bow {
            return false; // Preserve the original spin path in show().
        }
        self.act(now, 1.48, LINE, vec![
            (0.0, REST, EASE_BOTH),
            (0.17, pose(0.0, -6.0, 1.10, 0.79), EASE_BOTH),
            (0.34, pose(0.0, 2.0, 1.04, 0.91), EASE_BOTH),
            (0.49, pose(0.0, 7.0, 1.12, 0.76), EASE_BOTH),
            (0.68, pose(0.0, -2.0, 0.95, 1.07), EASE_BOTH),
            (0.82, pose(0.0, 0.0, 1.03, 0.96), EASE_BOTH),
            (1.0, REST, LINE),
        ]);
        self.fox.active = self.jump.is_some();
        true
    }

    /// The same pose act drives the tail; no independent timer or persistent wiggle.
    pub(super) fn fox_frame(&self, now: f64) -> Option<(f32, bool)> {
        if self.id != "fox" || !self.fox.active || !self.on || self.held || self.nap {
            return None;
        }
        let act = self.jump.as_ref()?;
        let t = ((now - act.at) / act.long as f64) as f32;
        if !(0.0..1.0).contains(&t) {
            return None;
        }
        // Counterbalance the bow with a pair of swishes, then settle smoothly.
        let keys = [(0.0, 0.0), (0.17, -25.0), (0.34, 12.0), (0.49, -27.0), (0.68, 13.0), (0.82, -5.0), (1.0, 0.0)];
        let i = keys.iter().rposition(|k| k.0 <= t).unwrap_or(0).min(keys.len() - 2);
        let ((a, x), (b, y)) = (keys[i], keys[i + 1]);
        let k = bend(EASE_BOTH, (t - a) / (b - a));
        Some((x + (y - x) * k, (0.15..0.83).contains(&t)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::{r, TEXT};

    fn fox() -> Pet {
        let mut p = Pet::new("fox", "none");
        p.sit(0.0, Some((16.0, 20.0, 32.0)), true);
        p
    }

    #[test]
    fn fox_bow_lifecycle_and_alternation() {
        let mut p = fox();
        p.show(1.0, &mut || 0.4);
        assert!(p.fox.active && !p.fox.next && p.busy(1.2) && !p.slight(1.2));
        let at = |t| 1.0 + 1.48 * t;
        assert!(p.fox_frame(0.9).is_none());
        assert_eq!(p.fox_frame(1.0), Some((0.0, false)));
        assert!(p.fox_frame(at(0.17)).unwrap().0 < -24.0);
        assert!(p.fox_frame(at(0.34)).unwrap().0 > 11.0);
        assert!(p.fox_frame(at(0.49)).unwrap().1);
        assert!(p.jump.as_ref().unwrap().now(at(0.49)).unwrap().sy < 0.77);
        assert!(!p.busy(2.49) && p.fox_frame(2.49).is_none());
        p.show(3.0, &mut || 0.4);
        assert!(p.fox.next && !p.fox.active);
        assert_eq!(p.jump.as_ref().unwrap().long, 0.9); // original fox spin
        assert!(p.jump.as_ref().unwrap().now(3.45).unwrap().turn > 90.0);
        p.show(5.0, &mut || 0.4);
        assert!(p.fox_frame(5.2).is_some());
        // A new trick replaces the bow; it does not queue animation work.
        p.show(5.3, &mut || 0.4);
        assert!(!p.fox.active && p.fox_frame(5.4).is_none());

        for interruption in 0..6 {
            let mut p = fox();
            p.show(1.0, &mut || 0.4);
            match interruption {
                0 => p.sit(1.2, None, true),
                1 => { p.lift(1.2); }
                2 => p.sleep(1.2, true),
                3 => p.dress("cat", "hat"),
                4 => p.hop(1.2, 6.0),
                _ => p.eat(1.2),
            }
            assert!(!p.fox.active && p.fox_frame(1.3).is_none(), "{interruption}");
        }
        for id in super::super::super::yard::KINDS.into_iter().filter(|id| *id != "fox") {
            let mut p = Pet::new(id, "none");
            p.sit(0.0, Some((16.0, 20.0, 32.0)), true);
            p.show(1.0, &mut || 0.4);
            assert!(!p.fox.active && p.fox_frame(1.2).is_none(), "{id}");
        }
    }

    #[test]
    fn fox_bow_native_frames() {
        let mut p = Paint::off((720.0, 320.0), 2.0).expect("native Direct2D compositor");
        p.begin();
        for dark in [false, true] {
            let y = if dark { 160.0 } else { 0.0 };
            p.fill(r(0.0, y, 720.0, 160.0), 0.0, if dark { 0x202534ff } else { 0xf3e9dbff });
            let tint = if dark { 0xfff0dbff } else { 0x493120ff };
            for (n, time) in [0.0, 0.25, 0.50, 0.73, 1.0, 1.47].into_iter().enumerate() {
                let x = 56.0 + n as f32 * 120.0;
                for (cy, size, wear) in [(y + 60.0, 78.0, "none"), (y + 132.0, 32.0, "hat")] {
                    let mut pet = Pet::new("fox", wear);
                    pet.sit(0.0, Some((x, cy, size)), true);
                    pet.show(1.0, &mut || 0.4);
                    assert!(pet.fox_frame(1.0 + time).is_some());
                    pet.draw(&mut p, 1.0 + time, 0.0, 0.0);
                    assert!(pet.parts.iter().any(|q| q.ready.is_some()));
                }
                p.text(&format!("{time:.2}s"), TEXT, r(x - 24.0, y + 97.0, 64.0, 18.0), tint);
            }
        }
        p.end().unwrap();
        let pixels = p.dots();
        assert!(pixels.iter().any(|q| q == &[0x2b, 0x60, 0xe5, 0xff]), "native fox tail pixels missing");
        // Compare two native crops rather than relying solely on numeric pose values.
        let width = 1440;
        let crop = |center: usize| (20..180).flat_map(|y| pixels[y * width + center - 85..y * width + center + 85].iter().copied()).collect::<Vec<_>>();
        assert_ne!(crop(112), crop(352), "native bow differs from its resting frame");
        p.dump("fox-play-bow-native-frames");
    }
}
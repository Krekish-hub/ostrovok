//! Optional size of the expanded Home and settings panels; compact views keep the original surface.
use super::*;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};

const WIDTH: [f32; 3] = [404.0, 480.0, 544.0];
const LIST: [f32; 3] = [281.0, 350.0, 410.0];
const CANVAS: [(f32, f32); 3] = [STAGE, (560.0, 440.0), (640.0, 500.0)];

/// Calculate centered room in DIPs using the actual selected monitor work area.
/// A failed query falls back to original sizing. Tests have no native HWND.
pub(super) fn room(h: HWND, spot: Spot) -> (f32, f32) {
    if h.is_invalid() { return (640.0, 500.0); }
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let got = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: spot.x, y: spot.y }, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() };
    if !got || !spot.scale.is_finite() || spot.scale <= 0.0 { return STAGE; }
    let r = mi.rcWork;
    let x = (spot.x.saturating_sub(r.left)).min(r.right.saturating_sub(spot.x)).max(0);
    let y = r.bottom.saturating_sub(spot.y.max(r.top)).max(0);
    (x as f32 * 2.0 / spot.scale, y as f32 / spot.scale)
}

fn allowed(n: usize, room: (f32, f32)) -> usize {
    (1..=n.min(2)).rev().find(|&at| CANVAS[at].0 <= room.0 && CANVAS[at].1 <= room.1).unwrap_or(0)
}

impl Isle {
    pub(super) fn open_size_at(&self) -> usize {
        self.pref("open.size").as_u64().filter(|n| *n <= 2).unwrap_or(0) as usize
    }
    fn open_level(&self) -> usize { allowed(self.open_size_at(), self.room) }

    pub(super) fn open_size_pick(&mut self, n: usize) {
        if n <= 2 && n != self.open_size_at() {
            self.store("open.size", json!(n));
            if !self.h.is_invalid() { self.room = room(self.h, self.spot); }
            self.go();
        }
    }

    pub(super) fn width_for(&self, t: Tab) -> f32 {
        if t == Tab::Home || knobs::listed(t) { WIDTH[self.open_level()] } else { WIDTH[0] }
    }
    pub(super) fn open_width(&self) -> f32 { self.width_for(self.tab) }
    pub(super) fn open_list_limit(&self) -> f32 { LIST[self.open_level()] }

    /// Grow before drawing an expanded frame. Keep the larger surface during a
    /// close/transition until the old visual fits; idle goes back to the original.
    pub(super) fn adapt_stage(&mut self) -> bool {
        let n = if self.scene == Open && (self.tab == Tab::Home || knobs::listed(self.tab)) { self.open_level() } else { 0 };
        if n == 0 && self.stage == STAGE { return false; }
        let mut target = CANVAS[n];
        let old_fits = self.stage.0 <= self.room.0 && self.stage.1 <= self.room.1;
        if !old_fits {
            self.w = Spring::at(self.w.to);
            self.tall = Spring::at(self.tall.to);
        }
        if old_fits && (self.views[Open as usize].busy(self.now) || self.w.x > target.0 - 50.0 || self.tall.x > (target.1 - 20.0)) {
            target = (target.0.max(self.stage.0), target.1.max(self.stage.1));
        }
        let changed = self.stage != target;
        if target.0 < self.stage.0 || target.1 < self.stage.1 {
            if let Some(p) = &mut self.p { p.release_stage_buffers(); }
        }
        self.stage = target;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_monitor_and_modes() {
        assert_eq!(allowed(2, (640.0,500.0)), 2);
        assert_eq!(allowed(2, (639.0,500.0)), 1);
        assert_eq!(allowed(2, (560.0,439.0)), 0);
        assert_eq!(allowed(0, (2000.0,2000.0)), 0);
        let mut i = Isle::new(HWND::default(), Spot { x:0,y:0,scale:1.0,covered:false }, json!({}).as_object().unwrap(), Box::new(|_| {}), true);
        let idle = (i.w.to,i.tall.to);
        i.open_size_pick(2);
        assert_eq!((i.w.to,i.tall.to),idle);
        i.show(Tab::Settings);
        assert_eq!((i.w.to,i.tall.to),(544.0,460.0));
        assert!(i.adapt_stage());
        assert_eq!(i.stage, CANVAS[2]);
        i.show(Tab::Timer);
        assert_eq!(i.w.to,404.0);
        i.shut();
        i.adapt_stage();
        assert_eq!((i.w.to,i.tall.to),idle);
        assert_eq!(i.stage, STAGE);
        i.room=(560.0,440.0);
        i.show(Tab::Settings);
        assert_eq!((i.w.to,i.tall.to),(480.0,400.0));
        i.room=(640.0,500.0);
        i.go();
        i.adapt_stage();
        i.room=(560.0,440.0);
        i.go();
        i.adapt_stage();
        assert_eq!(i.stage, CANVAS[1]);
        // Missing and malformed preferences stay at the original size.
        for bad in [json!(-1),json!(3),json!("large")] {
            i.keep.insert("open.size".into(), bad);
            assert_eq!(i.open_size_at(),0);
        }
    }

    #[test]
    fn animated_surface_returns_to_compact() {
        let mut i=Isle::new(HWND::default(),Spot {x:0,y:0,scale:1.5,covered:false},json!({"open.size":2}).as_object().unwrap(),Box::new(|_| {}),false);
        assert_eq!(i.stage, STAGE);
        i.show(Tab::Settings);
        assert!(i.adapt_stage());
        for _ in 0..120 { i.now += 1.0/60.0; i.step(1.0/60.0); i.adapt_stage(); }
        assert_eq!(i.stage,CANVAS[2]);
        i.shut();
        assert!(!i.adapt_stage());
        for _ in 0..120 { i.now += 1.0/60.0; i.step(1.0/60.0); i.adapt_stage(); }
        assert_eq!(i.stage,STAGE);
        assert_eq!(i.size(),(720,540));
    }

    #[test]
    fn native_expanded_geometry() {
        use super::super::ui::{Key, Part};
        fn render(lang: &str) {
            for (n, scale, bg) in [(0,1.0,0), (1,1.5,0), (2,2.0,0), (0,1.0,2), (1,1.5,2), (2,2.0,2)] {
                let mut i = Isle::new(HWND::default(), Spot { x: 0, y: 0, scale, covered: false },
                    json!({"open.size":n, "pet":true,"sky":{"on":true},"look":{"bg":bg},"rings":["cpu","ram","batt","net"],"jot":true,"focus":true,"clip":true}).as_object().unwrap(), Box::new(|_| {}), true);
                i.fixed=Moment::of("2026-12-25T14:05:00");
                i.tick();
                i.heard(&json!({"t":"sys","cpu":62,"ram":34,"batt":80,"ac":true}));
                i.heard(&json!({"t":"sense","net":[12.4,0.3]}));
                i.heard(&json!({"t":"vol","v":45}));
                i.heard(&json!({"t":"bright","v":70}));
                i.heard(&json!({"t":"sky","state":"ok","v":-12,"feel":-17,"code":73,"day":true,"wind":4,"place":"Oslo","at":unix()}));
                i.show(Tab::Settings);
                i.adapt_stage();
                i.p=Some(Paint::off(i.stage,scale).expect("native paint"));
                i.frame(false).expect("render");
                let p=i.p.as_ref().unwrap();
                assert!(p.native());
                assert!(i.ui.hits.iter().any(|(_, k,_)| *k == Key(Part::Nav,"tab",Tab::Settings as usize)));
                let settings_rows=i.ui.hits.iter().filter(|(_,key,_)| key.0==Part::Options).count();
                assert!(settings_rows>2);
                for (a,_,_) in &i.ui.hits {
                    assert!(a.x>=-0.01 && a.right()<=i.stage.0+0.01 && a.y>=-0.01 && a.bottom()<=i.stage.1+0.01,"{a:?}");
                }
                p.dump(&format!("expanded-{lang}-{n}-{bg}-settings"));
                // Search from the real settings page to the option and confirm
                // the segment hit target is actually painted and reachable.
                let query=if lang=="ru" { "раскрытая панель" } else { "open panel" };
                query.encode_utf16().for_each(|c| i.knobs_letter(c));
                i.knobs_key(windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN,false,false);
                assert_eq!(i.tab,Tab::Look);
                i.step(1.0);
                i.frame(false).unwrap();
                let (a,key,_) = i.ui.hits.iter().find(|(_,key,_)| key.0==Part::Options && key.1=="open.size").copied().expect("size segment");
                assert_eq!(i.ui.at(a.mid(),false).map(|h|h.1),Some(key));
                i.p.as_ref().unwrap().dump(&format!("expanded-{lang}-{n}-{bg}-picker"));
                i.show(Tab::Home);
                i.adapt_stage();
                i.p=Some(Paint::off(i.stage,scale).unwrap());
                i.frame(false).unwrap();
                i.p.as_ref().unwrap().dump(&format!("expanded-{lang}-{n}-{bg}-home"));
                i.shut();
                i.adapt_stage();
                assert_eq!(i.stage, STAGE);
            }
        }
        render("ru");
        crate::lang::english(||render("en"));
    }
}
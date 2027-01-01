//! An original retro horizon: cached sky, sun, faceted hills and radial grid.
//! Only a fixed set of gently travelling crossbars is drawn each frame.
use super::ear::Song;
use super::scenes::{blend, rgb, see, soft, Kit, SkyKind, Tone, TALL};
use crate::paint::{mix, Paint, C};
use std::rc::Rc;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

const HORIZON: f32 = 680.0;
const BARS: usize = 12;

// Deliberately unequal facets leave a gap through which the sun is visible.
const FAR: [f32; 13] = [590., 475., 515., 425., 570., 615., 660., 600., 545., 450., 550., 490., 590.];
const NEAR: [f32; 13] = [600., 540., 625., 562., 648., 670., 677., 661., 605., 575., 620., 530., 600.];

fn ridge(x: f32, points: &[f32]) -> (f32, f32) {
    let n = x.clamp(0.0, 1.0) * (points.len() - 1) as f32;
    let i = (n as usize).min(points.len() - 2);
    let frac = n - i as f32;
    (points[i] + (points[i + 1] - points[i]) * frac, if points[i + 1] > points[i] { 0.18 } else { 0.0 })
}

pub struct Horizon {
    wide: f32,
    scale: f32,
    backdrop: Rc<ID2D1Bitmap1>,
    grid: C,
}

impl Horizon {
    pub(super) fn new(kit: &Kit, p: &Paint, tone: Tone, wide: f32, scale: f32) -> Result<Self> {
        let top = rgb(mix(0x0b102bff, tone.top, 0.48 + 0.42 * tone.day));
        let dusk = rgb(mix(0x643271ff, tone.haze, 0.52 + 0.40 * tone.day));
        let glow = rgb(mix(0xfb778fff, tone.light, 0.26 + 0.52 * tone.day));
        let gold = rgb(mix(0xffcb82ff, tone.light, 0.27 + 0.65 * tone.day));
        let far = rgb(mix(0x24203dff, tone.low, 0.48));
        let near = rgb(mix(0x12162bff, tone.ink, 0.6));
        let floor = rgb(mix(0x100d2bff, tone.ink, 0.43));
        let grid = mix(0x945ac6ff, tone.light, 0.32);
        let grid_rgb = rgb(grid);
        let cx = wide * (0.50 + tone.sun.unwrap_or(0.0).clamp(-1.0, 1.0) * 0.12);
        let cy = 432.0 - 165.0 * tone.day;
        let radius = (wide * 0.29).min(186.0);
        let backdrop = kit.sky(p, wide, scale, SkyKind::Horizon, tone, [0; 4], move |x, y| {
            let u = (x - cx) / radius;
            let v = (y - cy) / radius;
            let d2 = u * u + v * v;
            let mut c = blend(top, dusk, soft(y / HORIZON));
            c = blend(c, glow, 0.40 * soft(1.0 - d2 / 10.0));
            let sun = blend(gold, glow, soft((v + 1.0) * 0.5));
            let stripe = if v > 0.10 {
                // Three increasingly wide horizontal gaps in the lower disc.
                let band = (v - 0.10) / 0.24;
                soft((band.fract() - 0.06 - 0.075 * band) * 18.0)
            } else { 1.0 };
            c = blend(c, sun, soft((1.0 - d2) * radius * 0.75) * stripe);
            let (f, fs) = ridge(x / wide, &FAR);
            c = blend(c, blend(far, dusk, fs), soft(y - f + 0.5));
            let (n, ns) = ridge(x / wide, &NEAR);
            c = blend(c, blend(near, far, ns), soft(y - n + 0.5));
            // Ground rays are part of the immutable bitmap, not per-frame geometry.
            if y >= HORIZON {
                let depth = ((y - HORIZON) / (TALL - HORIZON)).max(0.0);
                c = blend(blend(floor, dusk, 0.20 * (1.0 - depth).powi(3)), floor, depth);
                let spacing = 136.0 * depth;
                if spacing > 1.0 {
                    let ray = (x - wide * 0.5) / spacing;
                    let index = ray.round();
                    // A ray's apparent spacing depends on its angle. Fade densely
                    // packed rays before sampling them to avoid horizon moire.
                    let slope = index * 136.0 / (TALL - HORIZON);
                    let across = spacing / (1.0 + slope * slope).sqrt();
                    let to_line = (ray - index).abs() * across;
                    let visibility = soft((across - 3.0) / 10.0) * soft((40.0 - index.abs()) / 6.0);
                    c = blend(c, grid_rgb, 0.30 * soft(1.55 - to_line) * visibility);
                }
                c = blend(c, glow, 0.22 * soft(1.0 - depth * 65.0));
            }
            c
        })?;
        Ok(Self { wide, scale, backdrop, grid })
    }

    pub(super) fn draw(&self, kit: &Kit, p: &Paint, time: f32, song: &Song) {
        kit.put(p, &self.backdrop, self.scale, 0.0, 0.0);
        let phase = (time * 0.085).rem_euclid(1.0);
        let beat = 0.15 * song.on * song.low;
        for i in 0..BARS {
            let depth = (i as f32 / BARS as f32 + phase).fract();
            let y = HORIZON + (TALL - HORIZON) * depth.powi(3);
            // Fade at both ends so the continuous loop doesn't pop.
            let alpha = (0.24 + beat) * soft(depth * 4.0) * soft((1.0 - depth) * 8.0);
            kit.line(p, (0.0, y), (self.wide, y), 0.8 + 1.5 * depth, see(self.grid, alpha));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall::scenes::{Mouse, Scene, TONES};

    #[test]
    fn horizon_native_frames() {
        for (wide, scale) in [(1920.0, 0.5), (607.5, 0.5), (2560.0, 0.5)] {
            let mut p = Paint::off((wide, TALL), scale).expect("Direct2D required for native horizon");
            let kit = Kit::new(&p).unwrap();
            let tone = TONES[0];
            let mut scene = Scene::new(&kit, &p, "neon-horizon", tone, wide, scale).unwrap();
            assert!(matches!(scene, Scene::Horizon(_)));
            let m = Mouse::default();
            let mut song = Song::default();
            let dt = 1.0 / 60.0;
            let mut frame = |t, song: &Song| {
                p.begin();
                assert!(!scene.draw(&kit, &p, t, dt, &m, song));
                p.end().unwrap();
                p.dots()
            };
            let first = frame(40.0, &song);
            assert_eq!(first, frame(40.0, &song), "calm time does not advance");
            let moved = frame(40.8, &song);
            assert_ne!(first, moved, "native grid moves");
            let top = (wide * scale) as usize * (HORIZON * scale - 2.0) as usize;
            assert_eq!(first[..top], moved[..top], "cached sky and hills are unchanged");
            song.on = 1.0;
            song.low = 1.0;
            assert_ne!(moved, frame(40.8, &song), "music affects only grid intensity");
        }
    }

    #[test]
    #[ignore = "opt-in native offscreen preview, no desktop changes"]
    fn horizon_preview() {
        let (wide, scale) = (1920.0, 0.75);
        let mut p = Paint::off((wide, TALL), scale).expect("Direct2D required for native horizon");
        let kit = Kit::new(&p).unwrap();
        let tone = TONES[0];
        let h = Horizon::new(&kit, &p, tone, wide, scale).unwrap();
        for n in 0..3 {
            p.begin();
            h.draw(&kit, &p, 40.0 + n as f32 * 0.45, &Song::default());
            p.end().unwrap();
            p.dump(&format!("neon-horizon-{n}"));
        }
    }
}
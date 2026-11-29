// The ring of the dial: the track, the part up to the target and the knob, drawn straight into
// the frame after Slint has drawn the page (dial.slint leaves them out). It follows the ring
// at once: a frame of it costs well under a millisecond, where the same arc as a Slint Path
// cost about 100 ms on the J49, because its dirty region was the whole circle.
//
// The geometry is that of dial.slint and theme.slint: centre (160, 160), angle 0 straight down
// and growing clockwise, the track from 45 to 315 degrees on the radius 152 - dial / 2, round
// ends, the knob a disc of dial + 4 with a disc of dial - 2 in the track colour inside.

pub struct Ring {
    dial: u32,
    /// the pixels this ring may paint: (index in the frame, angle in degrees, radius)
    px: Vec<(u32, f32, f32)>,
    /// per pixel of `px`: the frame without the value (background and track), and with the
    /// value arc everywhere; made again when a colour changes. A frame then only picks one of
    /// the two per pixel and computes the few pixels around the end of the value and the knob.
    key: [u32; 8],
    base: Vec<u32>,
    full: Vec<u32>,
}

#[derive(Clone, Copy)]
pub struct RingState {
    pub target_angle: f32,
    pub heat_mode: bool,
    pub heating: bool,
    pub track: u32,
    pub surface2: u32,
    pub strong: u32,
    pub bg: u32,
    pub bg2: u32,
    pub soft: bool,
}

const A0: f32 = 45.0;
const A1: f32 = 315.0;

fn mix(a: u32, b: u32, t: f32) -> u32 {
    // b over a, t = cover of b
    let t = t.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        ((x + (y - x) * t + 0.5) as u32).min(255) << s
    };
    ch(16) | ch(8) | ch(0)
}

impl Ring {
    pub fn new(dial: u32) -> Ring {
        let r_mid = 152.0 - dial as f32 / 2.0;
        let reach = (dial as f32 + 4.0) / 2.0 + 1.5; // the knob, and a pixel of edge
        // the ends of the track and the knob at its ends reach some degrees into the gap
        let extra = (reach / r_mid).to_degrees() + 1.0;
        let mut px = Vec::new();
        for y in 0..320u32 {
            for x in 0..320u32 {
                let (dx, dy) = (x as f32 + 0.5 - 160.0, y as f32 + 0.5 - 160.0);
                let r = (dx * dx + dy * dy).sqrt();
                if (r - r_mid).abs() > reach {
                    continue;
                }
                let mut a = (-dx).atan2(dy).to_degrees();
                if a < 0.0 {
                    a += 360.0;
                }
                if a < A0 - extra || a > A1 + extra {
                    continue;
                }
                px.push((y * 320 + x, a, r));
            }
        }
        Ring { dial, px, key: [u32::MAX; 8], base: Vec::new(), full: Vec::new() }
    }
    pub fn dial(&self) -> u32 {
        self.dial
    }
    /// The colour of one pixel: background, track, value up to `ta`, knob at `ta` (`knob`).
    fn pixel(&self, x: f32, y: f32, a: f32, r: f32, s: &RingState, value: u32, ta: f32, knob: bool) -> u32 {
        let w = self.dial as f32;
        let r_mid = 152.0 - w / 2.0;
        let half = w / 2.0;
        let at = |a: f32| -> (f32, f32) { let t = a.to_radians(); (160.0 - r_mid * t.sin(), 160.0 + r_mid * t.cos()) };
        let stroke = |a0: f32, a1: f32| -> f32 {
            if a >= a0 && a <= a1 {
                (r - r_mid).abs() - half
            } else {
                let (e0, e1) = (at(a0), at(a1));
                let d0 = ((x - e0.0).powi(2) + (y - e0.1).powi(2)).sqrt();
                let d1 = ((x - e1.0).powi(2) + (y - e1.1).powi(2)).sqrt();
                d0.min(d1) - half
            }
        };
        let bg = if s.soft { mix(s.bg, s.bg2, y / 320.0) } else { s.bg };
        let mut c = mix(bg, s.surface2, 0.5 - stroke(A0, A1));
        if s.heat_mode {
            c = mix(c, value, 0.5 - stroke(A0, ta));
            if knob {
                let (kx, ky) = at(ta);
                let dk = ((x - kx).powi(2) + (y - ky).powi(2)).sqrt();
                c = mix(c, s.strong, 0.5 - (dk - (w + 4.0) / 2.0));
                c = mix(c, s.track, 0.5 - (dk - (w - 2.0) / 2.0));
            }
        }
        c
    }
    /// Paint the ring into a frame of 320 x 320 XRGB pixels.
    pub fn draw(&mut self, frame: &mut [u32], s: &RingState) {
        let value = if s.heating { s.track } else { mix(s.surface2, s.track, 0.75) };
        let key = [s.bg, s.bg2, s.soft as u32, s.surface2, value, s.track, s.strong, s.heat_mode as u32];
        if key != self.key {
            self.key = key;
            let xy = |i: u32| ((i % 320) as f32 + 0.5, (i / 320) as f32 + 0.5);
            let off = RingState { heat_mode: false, ..*s };
            self.base = self.px.iter().map(|&(i, a, r)| { let (x, y) = xy(i); self.pixel(x, y, a, r, &off, value, A0, false) }).collect();
            self.full = self.px.iter().map(|&(i, a, r)| { let (x, y) = xy(i); self.pixel(x, y, a, r, s, value, A1 + 40.0, false) }).collect();
        }
        let w = self.dial as f32;
        let r_mid = 152.0 - w / 2.0;
        let ta = s.target_angle.clamp(A0, A1);
        // around the end of the value: the knob and its edge, in degrees
        let near = ((w + 4.0) / 2.0 + 2.0) / r_mid * 57.3;
        for (k, &(i, a, r)) in self.px.iter().enumerate() {
            frame[i as usize] = if !s.heat_mode || a > ta + near {
                self.base[k]
            } else if a < ta - near && a >= A0 {
                self.full[k]
            } else if a < A0 {
                // the round start of the track and the value, before 45 degrees
                if s.heat_mode { self.full[k] } else { self.base[k] }
            } else {
                let (x, y) = ((i % 320) as f32 + 0.5, (i / 320) as f32 + 0.5);
                self.pixel(x, y, a, r, s, value, ta, true)
            };
        }
    }
}

// The ring of the dial: the track, the part up to the target and the knob, drawn straight into
// the frame after Slint has drawn the page (dial.slint leaves them out). It follows the ring
// at once: a frame of it costs well under a millisecond, where the same arc as a Slint Path
// cost about 100 ms on the J49, because its dirty region was the whole circle.
//
// The geometry is that of dial.slint and theme.slint: centre (160, 160), angle 0 straight down
// and growing clockwise, the track from 45 to 315 degrees on the radius r_out - dial / 2 (r_out
// 152 unless the face of the theme says otherwise), round
// ends, the knob a disc of dial + 4 with a disc of dial - 2 in the track colour inside.

pub struct Ring {
    dial: u32,
    /// the outer radius of the track (152 in the default theme; a face of a theme can choose)
    r_out: f32,
    /// the pixels this ring may paint, sorted by angle: (index in the frame, angle in degrees,
    /// radius, x, y)
    px: Vec<(u32, f32, f32, f32, f32)>,
    /// per pixel of `px`: the frame without the value (background and track), and with the
    /// value arc everywhere; made again when a colour changes. A frame picks one of the two per
    /// pixel and blends the knob over it. Only pixels between the last and the new angle are
    /// painted, unless the whole ring must be painted (first frame, Slint drew over it).
    key: [u32; 8],
    base: Vec<u32>,
    full: Vec<u32>,
    last: Option<f32>,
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
    pub fn new(dial: u32, r_out: f32) -> Ring {
        let r_mid = r_out - dial as f32 / 2.0;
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
                px.push((y * 320 + x, a, r, x as f32 + 0.5, y as f32 + 0.5));
            }
        }
        px.sort_by(|p, q| p.1.total_cmp(&q.1));
        Ring { dial, r_out, px, key: [u32::MAX; 8], base: Vec::new(), full: Vec::new(), last: None }
    }
    pub fn r_out(&self) -> f32 {
        self.r_out
    }
    pub fn dial(&self) -> u32 {
        self.dial
    }
    /// The colour of one pixel: background, track, value up to `ta`, knob at `ta` (`knob`).
    fn pixel(&self, x: f32, y: f32, a: f32, r: f32, s: &RingState, value: u32, ta: f32, knob: bool) -> u32 {
        let w = self.dial as f32;
        let r_mid = self.r_out - w / 2.0;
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
    /// Paint the ring into a frame of 320 x 320 XRGB pixels. `all`: paint every pixel of the
    /// ring (the frame under it was drawn anew), else only what changed since the last frame.
    pub fn draw(&mut self, frame: &mut [u32], s: &RingState, all: bool) {
        let value = if s.heating { s.track } else { mix(s.surface2, s.track, 0.75) };
        let key = [s.bg, s.bg2, s.soft as u32, s.surface2, value, s.track, s.strong, s.heat_mode as u32];
        let mut all = all || self.last.is_none();
        if key != self.key {
            self.key = key;
            all = true;
            let off = RingState { heat_mode: false, ..*s };
            self.base = self.px.iter().map(|&(_, a, r, x, y)| self.pixel(x, y, a, r, &off, value, A0, false)).collect();
            self.full = self.px.iter().map(|&(_, a, r, x, y)| self.pixel(x, y, a, r, s, value, A1 + 40.0, false)).collect();
        }
        let w = self.dial as f32;
        let r_mid = self.r_out - w / 2.0;
        let ta = if s.heat_mode { s.target_angle.clamp(A0, A1) } else { A0 - 90.0 };
        let near = ((w + 4.0) / 2.0 + 2.0) / r_mid * 57.3;
        let last = self.last.unwrap_or(ta);
        self.last = Some(ta);
        // the pixels to paint: by angle, from just before the lower to just after the higher
        let (lo, hi) = if all { (f32::MIN, f32::MAX) } else { (last.min(ta) - near, last.max(ta) + near) };
        if !all && (last - ta).abs() < 1e-4 {
            return;
        }
        let start = self.px.partition_point(|p| p.1 < lo);
        let end = self.px.partition_point(|p| p.1 <= hi);
        let t = ta.to_radians();
        let (kx, ky) = (160.0 - r_mid * t.sin(), 160.0 + r_mid * t.cos());
        let (ro, ri) = ((w + 4.0) / 2.0, (w - 2.0) / 2.0);
        let (lim_o, lim_i) = ((ro + 1.0) * (ro + 1.0), (ri + 1.0) * (ri + 1.0));
        for k in start..end {
            let (i, a, _, x, y) = self.px[k];
            let mut c = if a < ta { self.full[k] } else { self.base[k] };
            if s.heat_mode && (a - ta).abs() <= near {
                // the knob: a disc in the strong colour with one in the track colour inside;
                // a square root only for the pixels on an edge
                let d2 = (x - kx) * (x - kx) + (y - ky) * (y - ky);
                if d2 < lim_o {
                    let d = d2.sqrt();
                    c = mix(c, s.strong, 0.5 - (d - ro));
                    if d2 < lim_i {
                        c = mix(c, s.track, 0.5 - (d - ri));
                    }
                }
            }
            frame[i as usize] = c;
        }
    }
}

// The ring of the dial: the track, the value arcs and the knobs, drawn straight into the frame
// after Slint has drawn the page (dial.slint leaves them out). It follows the ring at once: a
// frame of it costs well under a millisecond, where the same arc as a Slint Path cost about
// 100 ms on the J49, because its dirty region was the whole circle.
//
// The geometry is that of dial.slint and theme.slint: centre (160, 160), angle 0 straight down
// and growing clockwise, the track from 45 to 315 degrees on the radius r_out - dial / 2 (r_out
// 152 unless the face of the theme says otherwise), round ends, a knob a disc of dial + 4 with a
// disc of dial - 2 in its own colour inside.
//
// Two value arcs, each with a knob at its end:
//   low:  from the left end (45 degrees) up to its angle: heating (mode heat, auto)
//   high: from its angle to the right end (315 degrees): cooling (mode cool, auto)

pub struct Ring {
    dial: u32,
    /// the outer radius of the track (152 in the default theme; a face of a theme can choose)
    r_out: f32,
    /// the pixels this ring may paint, sorted by angle: (index in the frame, angle in degrees,
    /// radius, x, y)
    px: Vec<(u32, f32, f32, f32, f32)>,
    /// per pixel of `px`: the frame without a value (background and track), and per colour the
    /// frame with the value arc everywhere; made again when a colour of the background changes.
    /// A frame picks one per pixel and blends the knobs over it. Only pixels near the last and
    /// the new angles are painted, unless the whole ring must be painted (first frame, Slint
    /// drew over it).
    key: [u32; 5],
    base: Vec<u32>,
    full: Vec<(u32, Vec<u32>)>,
    /// what the last frame showed
    last: Option<RingState>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct RingState {
    /// the heating arc: up to this angle, in this colour, its knob with this colour inside
    pub low: Option<Arc>,
    /// the cooling arc: from this angle to the right end
    pub high: Option<Arc>,
    pub surface2: u32,
    pub strong: u32,
    pub bg: u32,
    pub bg2: u32,
    pub soft: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Arc {
    pub angle: f32,
    pub color: u32,
    pub knob: u32,
}

const A0: f32 = 45.0;
const A1: f32 = 315.0;

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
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
        Ring { dial, r_out, px, key: [u32::MAX; 5], base: Vec::new(), full: Vec::new(), last: None }
    }
    pub fn r_out(&self) -> f32 {
        self.r_out
    }
    pub fn dial(&self) -> u32 {
        self.dial
    }
    /// The colour of one pixel: background, track, and the whole track in `value` (if any).
    fn pixel(&self, x: f32, y: f32, a: f32, r: f32, s: &RingState, value: Option<u32>) -> u32 {
        let w = self.dial as f32;
        let r_mid = self.r_out - w / 2.0;
        let half = w / 2.0;
        let at = |a: f32| -> (f32, f32) { let t = a.to_radians(); (160.0 - r_mid * t.sin(), 160.0 + r_mid * t.cos()) };
        let stroke = if (A0..=A1).contains(&a) {
            (r - r_mid).abs() - half
        } else {
            let (e0, e1) = (at(A0), at(A1));
            let d0 = ((x - e0.0).powi(2) + (y - e0.1).powi(2)).sqrt();
            let d1 = ((x - e1.0).powi(2) + (y - e1.1).powi(2)).sqrt();
            d0.min(d1) - half
        };
        let bg = if s.soft { mix(s.bg, s.bg2, y / 320.0) } else { s.bg };
        mix(bg, value.unwrap_or(s.surface2), 0.5 - stroke)
    }
    /// The frame with the value arc everywhere in colour `c` (made once per colour).
    fn full_of(&mut self, c: u32, s: &RingState) -> usize {
        if let Some(i) = self.full.iter().position(|(k, _)| *k == c) {
            return i;
        }
        let v: Vec<u32> = self.px.iter().map(|&(_, a, r, x, y)| self.pixel(x, y, a, r, s, Some(c))).collect();
        if self.full.len() >= 6 {
            self.full.remove(0);
        }
        self.full.push((c, v));
        self.full.len() - 1
    }
    /// Paint the ring into a frame of 320 x 320 XRGB pixels. `all`: paint every pixel of the
    /// ring (the frame under it was drawn anew), else only what changed since the last frame.
    pub fn draw(&mut self, frame: &mut [u32], s: &RingState, all: bool) {
        let key = [s.bg, s.bg2, s.soft as u32, s.surface2, s.strong];
        let mut all = all || self.last.is_none();
        if key != self.key {
            self.key = key;
            all = true;
            self.full.clear();
            self.base = self.px.iter().map(|&(_, a, r, x, y)| self.pixel(x, y, a, r, s, None)).collect();
        }
        let clamp = |o: Option<Arc>| o.map(|a| Arc { angle: a.angle.clamp(A0, A1), ..a });
        let (low, high) = (clamp(s.low), clamp(s.high));
        let last = self.last.replace(RingState { low, high, ..*s });
        if !all && last == Some(RingState { low, high, ..*s }) {
            return;
        }
        let w = self.dial as f32;
        let r_mid = self.r_out - w / 2.0;
        let near = ((w + 4.0) / 2.0 + 2.0) / r_mid * 57.3;
        // the parts to paint: around each old and new angle; a change of colour paints the arc
        let mut spans: Vec<(f32, f32)> = Vec::new();
        if all {
            spans.push((f32::MIN, f32::MAX));
        } else {
            let old = last.unwrap();
            for (o, n, left) in [(old.low, low, true), (old.high, high, false)] {
                if o == n {
                    continue;
                }
                let ang = |a: Option<Arc>| a.map(|a| a.angle);
                let (oa, na) = (ang(o), ang(n));
                let colour_changed = o.map(|a| (a.color, a.knob)) != n.map(|a| (a.color, a.knob));
                if colour_changed || oa.is_none() || na.is_none() {
                    // the whole arc, old and new
                    let hi = oa.unwrap_or(A0).max(na.unwrap_or(A0));
                    let lo = oa.unwrap_or(A1).min(na.unwrap_or(A1));
                    spans.push(if left { (f32::MIN, hi + near) } else { (lo - near, f32::MAX) });
                } else {
                    let (a, b) = (oa.unwrap(), na.unwrap());
                    spans.push((a.min(b) - near, a.max(b) + near));
                }
            }
        }
        if let Some(a) = low {
            self.full_of(a.color, s);
        }
        if let Some(a) = high {
            self.full_of(a.color, s);
        }
        // (looked up after both: making one may drop an old one from the front)
        let find = |c: u32, f: &Vec<(u32, Vec<u32>)>| f.iter().position(|(k, _)| *k == c);
        let fl = low.and_then(|a| find(a.color, &self.full));
        let fh = high.and_then(|a| find(a.color, &self.full));
        let at = |a: f32| { let t = a.to_radians(); (160.0 - r_mid * t.sin(), 160.0 + r_mid * t.cos()) };
        let knobs: Vec<(f32, (f32, f32), u32)> = [low, high].iter().flatten().map(|a| (a.angle, at(a.angle), a.knob)).collect();
        let (ro, ri) = ((w + 4.0) / 2.0, (w - 2.0) / 2.0);
        let (lim_o, lim_i) = ((ro + 1.0) * (ro + 1.0), (ri + 1.0) * (ri + 1.0));
        for (lo, hi) in spans {
            let start = self.px.partition_point(|p| p.1 < lo);
            let end = self.px.partition_point(|p| p.1 <= hi);
            for k in start..end {
                let (i, a, _, x, y) = self.px[k];
                let mut c = match (low, high) {
                    (Some(l), _) if a < l.angle => self.full[fl.unwrap()].1[k],
                    (_, Some(h)) if a > h.angle => self.full[fh.unwrap()].1[k],
                    _ => self.base[k],
                };
                for &(ka, (kx, ky), inner) in &knobs {
                    if (a - ka).abs() > near {
                        continue;
                    }
                    // the knob: a disc in the strong colour with one in its own colour inside;
                    // a square root only for the pixels on an edge
                    let d2 = (x - kx) * (x - kx) + (y - ky) * (y - ky);
                    if d2 < lim_o {
                        let d = d2.sqrt();
                        c = mix(c, s.strong, 0.5 - (d - ro));
                        if d2 < lim_i {
                            c = mix(c, inner, 0.5 - (d - ri));
                        }
                    }
                }
                frame[i as usize] = c;
            }
        }
    }
}

// The face of a theme: the dial page built from a list of components (docs/themes.md, "Your
// own dial"). A theme that has `item=` lines replaces the built-in dial with them:
//
//   item=text x=40 y=96 w=240 size=60 font=display color=strong align=center value={target}
//   item=ring r=152
//   item=bar x=110 y=230 w=100 h=6 value={humidity} color=info color2=surface2
//   item=icon icon=flame x=152 y=50 size=16 color=heat show={heating}
//
// One line is one component, drawn in the order of the lines. Values with spaces are quoted:
// value="{room} NOW". `{name}` in a text is a variable of the thermostat (VARS); `show=` takes a
// variable that is true or false, `!` before it turns it round. Shared by j49-screen-slint and
// j49-theme-preview (the theme maker), so both draw a face the same way.
use std::collections::HashMap;

/// The variables a face can show: (name, what it is). The program gives each as a text.
pub const VARS: [(&str, &str); 32] = [
    ("target", "the target temperature (21.5)"),
    ("target_whole", "the target before the separator (21)"),
    ("target_rest", "the target from the separator on (.5)"),
    ("room", "the room temperature (19.4, or -- without a sensor)"),
    ("humidity", "the humidity of the room in % (48)"),
    ("state", "what the heating does: HEATING, IDLE, OFF, ..."),
    ("mode", "the mode: HEAT or OFF, in the language of the thermostat"),
    ("heating", "true while the heating runs"),
    ("heat_mode", "true while the mode is heat"),
    ("away", "true while away is on"),
    ("schedule", "true while the schedule is on"),
    ("touched", "true for a moment after the target was changed"),
    ("next", "the next step of the schedule, or a wait indication"),
    ("busy", "true while the hotspot opens or closes, or an update runs"),
    ("dots", "growing dots while busy"),
    ("clock", "the time (12:30)"),
    ("date", "the date (30-11)"),
    ("wifi", "true while the WiFi has a network"),
    ("wifi_bars", "the WiFi signal, 0 to 3"),
    ("battery", "the battery voltage (3.85)"),
    ("off_text", "the word for off"),
    ("now", "NOW and the humidity, as on the built-in dial (NOW 48%)"),
    ("auto", "true while the mode is auto (two targets: heat_to and cool_to)"),
    ("heat_to", "mode auto: heat when the room is below this (19.5)"),
    ("cool_to", "mode auto: cool when the room is above this (21.0)"),
    ("one_target", "true while the mode has one target (heat or cool, not auto): show {target} then"),
    ("cool_mode", "true while the mode is cool ({target} is then the cool target)"),
    ("cooling", "true while it cools (or, with cooling over MQTT, would cool)"),
    ("heat_label", "the word for heat (HEAT), for under {heat_to}"),
    ("cool_label", "the word for cool (COOL), for under {cool_to}"),
    ("saving", "true while battery saving is on (the saving mode or the long sleep)"),
    ("long_sleep", "true while the long sleep is on (the battery is low)"),
];

/// One `item=` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub kind: String,
    pub p: HashMap<String, String>,
}
/// The ring of the dial in a face (`item=ring`): drawn by the program (ring.rs), not by Slint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingSpec {
    /// the outer radius of the track
    pub r: f32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Face {
    pub items: Vec<Spec>,
    pub ring: Option<RingSpec>,
}
impl Face {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.ring.is_none()
    }
}

/// `key=value` pairs separated by spaces; a value in double quotes may hold spaces.
fn pairs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    loop {
        while it.peek().map(|c| c.is_whitespace()).unwrap_or(false) {
            it.next();
        }
        let mut key = String::new();
        while let Some(&c) = it.peek() {
            if c == '=' || c.is_whitespace() {
                break;
            }
            key.push(c);
            it.next();
        }
        if key.is_empty() {
            break;
        }
        let mut val = String::new();
        if it.peek() == Some(&'=') {
            it.next();
            if it.peek() == Some(&'"') {
                it.next();
                for c in it.by_ref() {
                    if c == '"' {
                        break;
                    }
                    val.push(c);
                }
            } else {
                while let Some(&c) = it.peek() {
                    if c.is_whitespace() {
                        break;
                    }
                    val.push(c);
                    it.next();
                }
            }
        }
        out.push((key, val));
    }
    out
}

/// The face of a theme from its text: the `item=` lines.
/// The face for every mode of a theme, else its first face (the preview of the theme maker gets
/// the face it shows as the face for every mode).
pub fn parse(theme: &str) -> Face {
    let first = theme
        .lines()
        .map(str::trim)
        .scan("theme".to_string(), |sec, l| {
            if let Some(n) = l.strip_prefix("face=") {
                *sec = n.trim().to_lowercase();
            }
            Some((sec.clone(), l.starts_with("item=")))
        })
        .find(|(_, item)| *item)
        .map(|(s, _)| s)
        .unwrap_or_default();
    parse_named(theme, &first)
}
/// One face of a theme: `item=` lines before any `face=` line are "theme" (every mode),
/// `face=heat|cool|auto|off` starts the face of that mode; "standard" is the built-in dial (no
/// components).
pub fn parse_named(theme: &str, name: &str) -> Face {
    let mut face = Face::default();
    if name == "standard" {
        return face;
    }
    let mut section = "theme".to_string();
    for l in theme.lines() {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("face=") {
            section = n.trim().to_lowercase();
            continue;
        }
        if section != name {
            continue;
        }
        let Some(rest) = l.strip_prefix("item=") else { continue };
        let mut ps = pairs(rest).into_iter();
        let Some((kind, _)) = ps.next() else { continue };
        let p: HashMap<String, String> = ps.collect();
        if kind == "ring" {
            face.ring = Some(RingSpec { r: num(p.get("r").map(|s| s.as_str())).unwrap_or(152.0).clamp(30.0, 160.0) });
            continue;
        }
        if ["text", "box", "bar", "arc", "icon", "disc", "roomtick"].contains(&kind.as_str()) {
            face.items.push(Spec { kind, p });
        }
    }
    face
}

fn num(s: Option<&str>) -> Option<f32> {
    let s = s?.trim().replace(',', ".");
    let n: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    n.parse().ok()
}

/// What a face needs from the program.
pub struct Ctx<'a> {
    /// a variable as text (VARS), None when there is none
    pub var: &'a dyn Fn(&str) -> Option<String>,
    /// a colour of the theme by its key, `state` and `track` included
    pub color: &'a dyn Fn(&str) -> Option<u32>,
    /// the room temperature as a number, for the tick on the ring
    pub room: Option<f32>,
    /// the thickness of the dial (theme key `dial`)
    pub dial: f32,
    /// the ring of the face, for the tick
    pub ring_r: f32,
}

fn subst(t: &str, c: &Ctx) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        match rest[i..].find('}') {
            Some(j) => {
                let name = &rest[i + 1..i + j];
                out.push_str(&(c.var)(name).unwrap_or_default());
                rest = &rest[i + j + 1..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}
fn truthy(v: &str) -> bool {
    !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off") || v == "--")
}
/// `show=`: a variable, in braces or not, `!` before it for "not".
fn shown(s: &Spec, c: &Ctx) -> bool {
    let Some(e) = s.p.get("show") else { return true };
    let (neg, e) = match e.strip_prefix('!') {
        Some(r) => (true, r),
        None => (false, e.as_str()),
    };
    let name = e.trim_start_matches('{').trim_end_matches('}');
    truthy(&(c.var)(name).unwrap_or_default()) != neg
}
/// Whether a component changes with the state of the thermostat: then it is not part of the
/// background image of the dial (`capture` in dial.slint).
pub fn is_dynamic(s: &Spec) -> bool {
    s.kind == "roomtick" || s.p.contains_key("show") || s.p.get("value").map(|v| v.contains('{') || !v.is_empty() && matches!(s.kind.as_str(), "bar" | "arc")).unwrap_or(false) || s.kind == "icon" && s.p.get("icon").map(|i| i == "wifi").unwrap_or(false)
}

/// The fields of one component, ready for FaceItem in dial.slint. (kind: 0 text, 1 box, 2 bar,
/// 3 arc, 4 icon, 5 disc; align: 0 left, 1 centre, 2 right; icon: 0 flame, 1 wifi, 2 drop,
/// 3 battery.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub size: f32,
    pub radius: f32,
    pub border: f32,
    pub frac: f32,
    pub a0: f32,
    pub a1: f32,
    pub text: String,
    pub display: bool,
    pub color: u32,
    pub color2: u32,
    pub track: bool,
    pub align: i32,
    pub icon: i32,
    pub dynamic: bool,
    pub visible: bool,
}

pub fn resolve(s: &Spec, c: &Ctx) -> Item {
    let f = |k: &str, d: f32| num(s.p.get(k).map(|v| v.as_str())).unwrap_or(d);
    let col = |k: &str, d: &str| {
        let v = s.p.get(k).map(|v| v.as_str()).unwrap_or(d);
        (c.color)(v).or_else(|| u32::from_str_radix(v.trim_start_matches('#'), 16).ok()).unwrap_or(0xffffff) & 0xffffff
    };
    let value = s.p.get("value").map(|v| subst(v, c)).unwrap_or_default();
    // a value between min and max (default 0..100) as 0..1
    let frac = || {
        let (lo, hi) = (f("min", 0.0), f("max", 100.0));
        num(Some(&value)).map(|v| ((v - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0)).unwrap_or(0.0)
    };
    let mut it = Item {
        x: f("x", 0.0),
        y: f("y", 0.0),
        w: f("w", 0.0),
        h: f("h", 0.0),
        size: f("size", 16.0),
        radius: f("radius", 0.0),
        border: f("border", 0.0),
        color: col("color", "text"),
        color2: col("color2", "surface2"),
        track: s.p.contains_key("color2") || matches!(s.kind.as_str(), "bar" | "arc"),
        align: match s.p.get("align").map(|v| v.as_str()) {
            Some("left") => 0,
            Some("right") => 2,
            _ => 1,
        },
        display: s.p.get("font").map(|v| v == "display").unwrap_or(false),
        dynamic: is_dynamic(s),
        visible: shown(s, c),
        ..Default::default()
    };
    match s.kind.as_str() {
        "text" => {
            it.kind = 0;
            it.text = value;
            it.track = false;
        }
        "box" => {
            it.kind = 1;
            it.color = col("color", "surface");
            it.color2 = col("color2", "line");
            it.track = it.border > 0.0;
        }
        "bar" => {
            it.kind = 2;
            it.color = col("color", "accent");
            it.frac = frac();
            if it.radius == 0.0 {
                it.radius = it.h / 2.0;
            }
        }
        "arc" | "roomtick" => {
            it.kind = 3;
            it.a0 = f("from", 45.0);
            it.a1 = f("to", 315.0);
            it.radius = f("r", 120.0);
            it.border = f("w", 8.0);
            it.color = col("color", "accent");
            it.frac = if s.p.contains_key("value") { frac() } else { 1.0 };
            if s.kind == "roomtick" {
                // the tick of the room temperature on the ring, as on the built-in dial
                let a = 45.0 + (c.room.unwrap_or(0.0).clamp(9.0, 32.0) - 9.0) / 23.0 * 270.0;
                it.a0 = a - 0.9;
                it.a1 = a + 0.9;
                it.frac = 1.0;
                it.radius = f("r", c.ring_r - c.dial - 5.5);
                it.border = f("w", 9.0);
                it.color = col("color", "info");
                it.track = false;
                it.visible &= c.room.is_some();
            }
        }
        "icon" => {
            it.kind = 4;
            it.icon = match s.p.get("icon").map(|v| v.as_str()) {
                Some("wifi") => 1,
                Some("drop") => 2,
                Some("battery") => 3,
                _ => 0,
            };
            it.color = col("color", "heat");
            if it.icon == 1 {
                // the bars of the WiFi icon: how many are lit, and red without a network
                let bars = num((c.var)("wifi_bars").as_deref()).unwrap_or(0.0);
                it.frac = bars / 3.0;
                if !truthy(&(c.var)("wifi").unwrap_or_default()) {
                    it.color = col("color2", "error");
                    it.frac = 1.0;
                }
                it.color2 = col("color2", "line");
            }
        }
        _ => {
            // disc: the raised disc of the soft style, centred on (x, y)
            it.kind = 5;
            it.radius = f("r", 122.0);
            it.x = f("x", 160.0);
            it.y = f("y", 160.0);
        }
    }
    it
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_fills_in() {
        let face = parse("name=X\nitem=text x=10 y=20 w=100 value=\"{room} IN\" font=display color=info\nitem=ring r=140\nitem=bar value={humidity} show=!away\nitem=nonsense\n");
        assert_eq!(face.items.len(), 2);
        assert_eq!(face.ring, Some(RingSpec { r: 140.0 }));
        let vars = |k: &str| match k {
            "room" => Some("19,4".to_string()),
            "humidity" => Some("48".into()),
            "away" => Some("0".into()),
            _ => None,
        };
        let colors = |k: &str| if k == "info" { Some(0x3dbdc9) } else { None };
        let c = Ctx { var: &vars, color: &colors, room: Some(19.4), dial: 16.0, ring_r: 140.0 };
        let t = resolve(&face.items[0], &c);
        assert_eq!((t.kind, t.text.as_str(), t.display, t.color, t.x), (0, "19,4 IN", true, 0x3dbdc9, 10.0));
        assert!(t.dynamic && t.visible);
        let b = resolve(&face.items[1], &c);
        assert_eq!(b.kind, 2);
        assert!((b.frac - 0.48).abs() < 1e-4 && b.visible);
        assert!(!is_dynamic(&parse("item=text value=HELLO").items[0]));
        assert!(!is_dynamic(&parse("item=box x=1").items[0]));
    }
}

/// The component as the struct of dial.slint (both crates that use this file generate it).
pub fn to_slint(i: &Item) -> crate::FaceItem {
    let c = |rgb: u32| slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    crate::FaceItem {
        kind: i.kind,
        x: i.x,
        y: i.y,
        w: i.w,
        h: i.h,
        size: i.size,
        radius: i.radius,
        border: i.border,
        frac: i.frac,
        a0: i.a0,
        a1: i.a1,
        text: i.text.as_str().into(),
        display: i.display,
        color: c(i.color),
        color2: c(i.color2),
        track: i.track,
        align: i.align,
        icon: i.icon,
        dynamic: i.dynamic,
        visible: i.visible,
    }
}

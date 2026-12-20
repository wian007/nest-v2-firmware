// j49-screen: the thermostat on the round panel of the Nest J49 (320x320), drawn into /dev/fb0.
//
// A dial like the thermostat card of Home Assistant: the target temperature large in the middle,
// an arc for it around the edge, the room temperature, what the heating does, clock and WiFi.
// Turn the ring to set the temperature; a click opens a menu (mode, schedule, away, status,
// settings). It also shows the login question of the web page and the installer's progress.
//
// It talks to the rest through files (docs/thermostat.md): settings in /var/lib/j49/thermostat
// and /var/lib/j49-screen/settings, state from /run/bpd/*, commands on /run/j49-screen.fifo.
//
//   j49-screen [--fb /dev/fb0] [--screen home|menu|status|settings|install] [--idle 25] [--once]
//   J49_DEMO=1 shows sample values, J49_LANG=<code> and J49_THEME=<name> choose language and
//   theme (for screenshots on a PC, without a backplate).
//
// This file is the whole app as a library: `run(&DefaultSkin)` is the program. Another look is
// a `Skin` of your own: a small program that calls `run` with it and replaces only the pages,
// the ring handling and the commands it wants different (docs/thermostat.md, "A skin of your
// own"). Everything else (the ring, settings, languages, themes, the web login question, the
// WiFi setup page, sleeping, tunes) stays this code.
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ======================================================================================
// Texts, locale and theme. All texts are in one file per language (tools/lang/<code>.txt),
// all colours in one file per theme (tools/themes/<name>.theme). English, Dutch and three
// themes are built in, so the program also runs where those files are not installed (the
// installer); files in /var/lib/j49 and /usr/share/j49 add to them or replace them.
// The choice is in /var/lib/j49/ui (lang=<code>, theme=<name>), shared with the web page.
// ======================================================================================
/// The look of the app. Every method has a default that is the public look, so a skin
/// implements only what it wants different.
pub trait Skin: Sync {
    /// The frame of a page (`P_*`, or a page of the skin's own from `P_SKIN` up). `t` is the
    /// time the screen has been lit, in seconds, for animation. None = the default frame.
    fn render(&self, _page: usize, _t: f32) -> Option<Fb> {
        None
    }
    /// A click of the ring on the page that is shown. true = handled here.
    fn click(&self, _page: &AtomicUsize) -> bool {
        false
    }
    /// One step of the ring (+1 clockwise). true = handled here.
    fn turn(&self, _page: &AtomicUsize, _step: i32) -> bool {
        false
    }
    /// Raw counts of the ring sensor (positive = clockwise), before they become steps: for
    /// something that follows the ring smoothly. true = these counts make no steps.
    fn ring(&self, _page: &AtomicUsize, _counts: i32) -> bool {
        false
    }
    /// Frames per second on this page, for a page that animates. None = the quiet default
    /// (often only while somebody is at the ring).
    fn fps(&self, _page: usize) -> Option<u32> {
        None
    }
    /// A line from the control FIFO, before the commands of the core. true = handled here.
    fn command(&self, _line: &str) -> bool {
        false
    }
    /// What this screen can do, for j49-mqtt (/run/j49-screen.caps).
    fn caps(&self) -> &'static str {
        "tune"
    }
    /// A page of the skin's own for `--screen <name>`.
    fn screen(&self, _name: &str) -> Option<usize> {
        None
    }
    /// Called once, before the first frame; `once` = a single frame is drawn (a screenshot),
    /// no threads are wanted.
    fn start(&self, _once: bool) {}
}
/// The public look: nothing replaced.
pub struct DefaultSkin;
impl Skin for DefaultSkin {}
static SKIN: std::sync::OnceLock<&'static dyn Skin> = std::sync::OnceLock::new();
fn skin() -> &'static dyn Skin {
    *SKIN.get().expect("run() sets the skin")
}
/// The first page number a skin may use for pages of its own.
pub const P_SKIN: usize = 16;

pub const UI_FILE: &str = "/var/lib/j49/ui";
pub const BUILTIN_LANGS: [(&str, &str); 2] = [("en", include_str!("../../lang/en.txt")), ("nl", include_str!("../../lang/nl.txt"))];
/// The interface between the screen program and the rest of the system (the files in /run and
/// /var/lib/j49 it reads and writes, the properties the Slint pages get). A skin (an own build
/// of the screen program, docs/skins.md) runs only when its number is the system's: raise it
/// when one of those changes in a way an older screen program would get wrong.
pub const SKIN_API: u32 = 1;
pub const BUILTIN_THEMES: [(&str, &str); 1] = [("default", include_str!("../../themes/default.theme"))];
pub type Texts = std::collections::HashMap<&'static str, &'static str>;
pub static TEXTS: Mutex<Option<(&'static Texts, &'static Texts)>> = Mutex::new(None); // chosen language, English
pub static UI_LANG: Mutex<String> = Mutex::new(String::new());
/// Is the language chosen (lang= in /var/lib/j49/ui)? The installer page writes it; when it did
/// not, the screen asks at the first start (the page P_LANG). There is no other place to change
/// it: the names Home Assistant gets from j49-mqtt follow it, and j49-mqtt waits for it.
pub static LANG_KNOWN: AtomicBool = AtomicBool::new(true);
pub static UI_THEME: Mutex<String> = Mutex::new(String::new());
/// Which start screen: chosen in /var/lib/j49/ui (splash=<style>) or on the web page.
pub const SPLASH_STYLES: [&str; 4] = ["logo", "name", "flame", "none"]; // the first is the default
pub static SPLASH_STYLE: AtomicU32 = AtomicU32::new(0);
pub static SPLASH_TITLE: Mutex<String> = Mutex::new(String::new()); // the large word on the start screen (theme: splash=)

/// key=value lines; "#" starts a comment line. The text is kept for the life of the program.
pub fn parse_kv(text: String) -> &'static Texts {
    let text: &'static str = Box::leak(text.into_boxed_str());
    let map: Texts = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    Box::leak(Box::new(map))
}
/// A language or theme file by name: the user's own, the installed one, the built-in one.
/// Where language, theme and font files are looked for: the user's own, then the installed
/// ones. J49_DATA=<dir> comes first when set (on a PC: the `tools` directory of the repository).
pub fn data_dirs() -> Vec<String> {
    let mut v: Vec<String> = std::env::var("J49_DATA").ok().into_iter().collect();
    v.extend(["/var/lib/j49".to_string(), "/usr/share/j49".to_string()]);
    v
}
pub fn find_file(kind: &str, name: &str, ext: &str, builtin: &[(&str, &str)]) -> Option<String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    for dir in data_dirs() {
        if let Ok(s) = std::fs::read_to_string(format!("{dir}/{kind}/{name}.{ext}")) {
            return Some(s);
        }
    }
    builtin.iter().find(|(n, _)| *n == name).map(|(_, t)| t.to_string())
}
/// Names of all languages or themes there are, built-in ones first.
pub fn list_files(kind: &str, ext: &str, builtin: &[(&str, &str)]) -> Vec<String> {
    let mut v: Vec<String> = builtin.iter().map(|(n, _)| n.to_string()).collect();
    for dir in ["/usr/share/j49", "/var/lib/j49"] {
        let Ok(rd) = std::fs::read_dir(format!("{dir}/{kind}")) else { continue };
        let mut found: Vec<String> = rd.flatten().filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(&format!(".{ext}")).map(String::from))).collect();
        found.sort();
        for n in found {
            if !v.contains(&n) {
                v.push(n);
            }
        }
    }
    v
}
pub fn set_language(code: &str) {
    let en = parse_kv(BUILTIN_LANGS[0].1.to_string());
    let (code, chosen) = match find_file("lang", code, "txt", &BUILTIN_LANGS) {
        Some(text) => (code, parse_kv(text)),
        None => ("en", en),
    };
    *TEXTS.lock().unwrap() = Some((chosen, en));
    *UI_LANG.lock().unwrap() = code.to_string();
}
/// The text for a key in the chosen language; English when the language lacks it; the key
/// itself when nobody has it (so a missing text is visible, not empty).
pub fn t(key: &'static str) -> &'static str {
    let g = TEXTS.lock().unwrap();
    match *g {
        Some((chosen, en)) => chosen.get(key).or_else(|| en.get(key)).copied().unwrap_or(key),
        None => key,
    }
}
/// A temperature the way this language writes it: "20.5" or "20,5", or whole Fahrenheit.
pub fn fmt_temp(celsius: f32) -> String {
    if t("locale.unit") == "F" {
        format!("{:.0}", celsius * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.1}", celsius).replace('.', t("locale.decimal"))
    }
}
/// (whole part, the rest with its separator) for the large target on the dial.
pub fn temp_parts(celsius: f32) -> (String, String) {
    let s = fmt_temp(celsius);
    match s.find(|c: char| !c.is_ascii_digit() && c != '-') {
        Some(i) => (s[..i].to_string(), s[i..].to_string()),
        None => (s, String::new()),
    }
}
pub fn fmt_clock(h: i32, m: i32) -> String {
    if t("locale.clock") == "12" {
        format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// The colours of the theme. Used as c::bg(), c::text(), ...
pub mod c {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub const KEYS: [&str; 15] = ["bg", "surface", "surface2", "line", "dim", "text", "strong", "accent", "heat", "ok", "error", "info", "black", "bg2", "accent2"];
    #[allow(clippy::declare_interior_mutable_const)]
    pub const Z: AtomicU32 = AtomicU32::new(0xFF00_0000);
    pub static COLORS: [AtomicU32; 15] = [Z; 15];
    /// style=soft: raised, rounded shapes with gradients (the Slint screen); else flat
    pub static SOFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub static DIAL: AtomicU32 = AtomicU32::new(14);
    pub fn get(i: usize) -> u32 {
        COLORS[i].load(Ordering::Relaxed)
    }
    pub fn bg() -> u32 { get(0) }
    pub fn surface() -> u32 { get(1) }
    pub fn surface2() -> u32 { get(2) }
    pub fn line() -> u32 { get(3) }
    pub fn dim() -> u32 { get(4) }
    pub fn text() -> u32 { get(5) }
    pub fn strong() -> u32 { get(6) }
    pub fn accent() -> u32 { get(7) }
    pub fn heat() -> u32 { get(8) }
    pub fn ok() -> u32 { get(9) }
    pub fn error() -> u32 { get(10) }
    pub fn info() -> u32 { get(11) }
    pub fn black() -> u32 { get(12) }
    /// the colour at the bottom of the background (the same as bg: no gradient)
    pub fn bg2() -> u32 { get(13) }
    /// the second colour of the accent gradient (the same as accent: no gradient)
    pub fn accent2() -> u32 { get(14) }
}
/// The two fonts of a theme (Slint screen): file names in themes/fonts/, `font_display=` for the
/// numbers and the clock, `font_text=` for everything small.
pub static FONT_DISPLAY: Mutex<String> = Mutex::new(String::new());
pub static FONT_TEXT: Mutex<String> = Mutex::new(String::new());
/// The `item=` lines of the theme: the face of its own a skin may draw instead of the built-in
/// dial (j49-screen-slint/src/face.rs). Empty for a theme without one.
pub static FACE_LINES: Mutex<String> = Mutex::new(String::new());
/// The faces of a theme, one per mode: `item=` lines before any `face=` line are the face for
/// every mode ("theme"); `face=heat`, `face=cool`, `face=auto` and `face=off` start the face for
/// that mode. The face shown follows the mode by itself; a mode without a face of its own gets
/// the face for every mode, and a theme without any gets the built-in dial ("standard").
pub fn face_names() -> Vec<String> {
    let text = FACE_LINES.lock().unwrap().clone();
    let mut names: Vec<String> = Vec::new();
    let mut section = "theme".to_string();
    for l in text.lines() {
        if let Some(n) = l.strip_prefix("face=") {
            section = n.trim().to_lowercase();
        } else if l.starts_with("item=") && !names.contains(&section) {
            names.push(section.clone());
        }
    }
    names
}
/// The face for the mode of now.
pub fn face_current() -> String {
    let names = face_names();
    let want = match HVAC_MODE.load(Ordering::Relaxed) {
        MODE_COOL => "cool",
        MODE_AUTO => "auto",
        MODE_OFF => "off",
        _ => "heat",
    };
    if names.iter().any(|n| n == want) {
        want.to_string()
    } else if names.iter().any(|n| n == "theme") {
        "theme".to_string()
    } else {
        "standard".to_string()
    }
}
pub fn apply_theme_text(text: &str) {
    let (mut has_bg2, mut has_accent2, mut soft) = (false, false, false);
    let face: String = text.lines().map(str::trim).filter(|l| l.starts_with("item=") || l.starts_with("face=")).map(|l| format!("{l}\n")).collect();
    if !face.is_empty() {
        *FACE_LINES.lock().unwrap() = face;
    }
    for l in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if k == "style" {
            soft = v == "soft";
        } else if let Some(i) = c::KEYS.iter().position(|n| *n == k) {
            has_bg2 |= k == "bg2";
            has_accent2 |= k == "accent2";
            if let Ok(rgb) = u32::from_str_radix(v.trim_start_matches('#'), 16) {
                c::COLORS[i].store(0xFF00_0000 | (rgb & 0x00FF_FFFF), Ordering::Relaxed);
            }
        } else if k == "font_display" {
            *FONT_DISPLAY.lock().unwrap() = v.to_string();
        } else if k == "font_text" {
            *FONT_TEXT.lock().unwrap() = v.to_string();
        } else if k == "splash_text" || k == "splash" {
            *SPLASH_TITLE.lock().unwrap() = v.to_uppercase().chars().take(8).collect();
        } else if k == "digits" || (k == "font" && v.parse::<u32>().is_ok()) {
            // the look of large text; a number in font= is the same thing (themes of before)
            let style = match v {
                "blocks" => Some(0),
                "dots" => Some(1),
                "smooth" => Some(2),
                "segments" => Some(3),
                "thin" => Some(4),
                n => n.parse::<u32>().ok().map(|n| n.min(4)),
            };
            if let Some(n) = style {
                BIG_FONT.store(n, Ordering::Relaxed);
            }
        } else if k == "font" {
            set_font(v);
        } else if k == "dial" {
            if let Ok(n) = v.parse::<u32>() {
                c::DIAL.store(n.clamp(4, 40), Ordering::Relaxed);
            }
        }
    }
    // a theme without a second colour has no gradient; a theme is flat unless it says soft
    if !has_bg2 {
        c::COLORS[13].store(c::bg(), Ordering::Relaxed);
    }
    if !has_accent2 {
        c::COLORS[14].store(c::accent(), Ordering::Relaxed);
    }
    c::SOFT.store(soft, Ordering::Relaxed);
}
pub fn set_theme(name: &str) {
    // the default first, so a theme only has to name what it changes (a face is not inherited)
    FACE_LINES.lock().unwrap().clear();
    apply_theme_text(BUILTIN_THEMES[0].1);
    let name = match find_file("themes", name, "theme", &BUILTIN_THEMES) {
        Some(text) => {
            apply_theme_text(&text);
            name
        }
        None => "default",
    };
    *UI_THEME.lock().unwrap() = name.to_string();
}
pub fn theme_title() -> String {
    let name = UI_THEME.lock().unwrap().clone();
    find_file("themes", &name, "theme", &BUILTIN_THEMES)
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("name=").map(|v| v.trim().to_uppercase())))
        .unwrap_or_else(|| name.to_uppercase())
}
pub fn load_ui() {
    let s = std::fs::read_to_string(UI_FILE).unwrap_or_default();
    let get = |key: &str| s.lines().find_map(|l| l.strip_prefix(key).and_then(|v| v.strip_prefix('=')).map(|v| v.trim().to_string()));
    // J49_LANG and J49_THEME win over the file (screenshots on a PC)
    let env = |k: &str| std::env::var(k).ok();
    let lang = env("J49_LANG").or_else(|| get("lang")).filter(|l| !l.is_empty());
    LANG_KNOWN.store(lang.is_some(), Ordering::Relaxed);
    set_language(&lang.unwrap_or_else(|| "en".into()));
    set_theme(&env("J49_THEME").or_else(|| get("theme")).unwrap_or_else(|| "default".into()));
    // J49_FONT tries a font with any theme (screenshots, the emulator)
    if let Some(font) = env("J49_FONT") {
        set_font(&font);
    }
    let style = env("J49_SPLASH").or_else(|| get("splash")).unwrap_or_default();
    SPLASH_STYLE.store(SPLASH_STYLES.iter().position(|s| *s == style).unwrap_or(0) as u32, Ordering::Relaxed);
}
/// Write lang= and theme=, keep whatever else is in the file.
pub fn save_ui() {
    let old = read_pending(UI_FILE).unwrap_or_default();
    // (splash= and anything else in the file is kept as it is)
    let mut out: String = old.lines().filter(|l| !l.starts_with("lang=") && !l.starts_with("theme=")).map(|l| format!("{l}\n")).collect();
    if LANG_KNOWN.load(Ordering::Relaxed) {
        out.push_str(&format!("lang={}\n", UI_LANG.lock().unwrap()));
    }
    out.push_str(&format!("theme={}\n", UI_THEME.lock().unwrap()));
    write_later(UI_FILE, out);
}
/// The next language or theme in the list (the Settings page steps through them).
pub fn next_of(list: Vec<String>, current: &str) -> String {
    let i = list.iter().position(|n| n == current).map(|i| (i + 1) % list.len()).unwrap_or(0);
    list.get(i).cloned().unwrap_or_else(|| current.to_string())
}

pub const W: usize = 320;
pub const H: usize = 320;
pub const CX: f32 = 160.0;
pub const CY: f32 = 160.0;
// 0xAARRGGBB; emitted little-endian -> bytes B,G,R,A = XRGB8888.
pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |sh: u32| {
        let av = ((a >> sh) & 0xff) as f32;
        let bv = ((b >> sh) & 0xff) as f32;
        (av + (bv - av) * t) as u32
    };
    0xFF000000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}
#[derive(Clone)]
pub struct Fb {
    pub buf: Vec<u32>,
}
#[allow(dead_code)]
impl Fb {
    pub fn new() -> Self {
        Fb { buf: vec![c::bg(); W * H] }
    }
    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            self.buf[y as usize * W + x as usize] = c;
        }
    }
    pub fn fill(&mut self, c: u32) {
        for p in self.buf.iter_mut() {
            *p = c;
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: u32) {
        let r2 = r * r;
        for yy in (cy - r) as i32..=(cy + r) as i32 {
            for xx in (cx - r) as i32..=(cx + r) as i32 {
                let dx = xx as f32 + 0.5 - cx;
                let dy = yy as f32 + 0.5 - cy;
                if dx * dx + dy * dy <= r2 {
                    self.put(xx, yy, c);
                }
            }
        }
    }
    // Annulus with the leading `frac` of the sweep in `fg`, rest in `track`.
    // Sweep starts at 12 o'clock, runs clockwise.
    pub fn ring(&mut self, cx: f32, cy: f32, r_in: f32, r_out: f32, frac: f32, fg: u32, track: u32) {
        let tau = std::f32::consts::PI * 2.0;
        let lead = frac.clamp(0.0, 1.0) * tau;
        for yy in (cy - r_out) as i32..=(cy + r_out) as i32 {
            for xx in (cx - r_out) as i32..=(cx + r_out) as i32 {
                let dx = xx as f32 + 0.5 - cx;
                let dy = yy as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                if d >= r_in && d <= r_out {
                    let mut a = dx.atan2(-dy);
                    if a < 0.0 {
                        a += tau;
                    }
                    self.put(xx, yy, if a <= lead { fg } else { track });
                }
            }
        }
    }
    pub fn circle_line(&mut self, cx: f32, cy: f32, r: f32, c: u32) {
        let steps = (r * 8.0) as i32 + 32;
        let tau = std::f32::consts::PI * 2.0;
        for i in 0..steps {
            let a = tau * i as f32 / steps as f32;
            self.put((cx + r * a.sin()) as i32, (cy - r * a.cos()) as i32, c);
        }
    }
    pub fn round_mask(&mut self, r: f32) {
        let r2 = r * r;
        for yy in 0..H {
            for xx in 0..W {
                let dx = xx as f32 + 0.5 - CX;
                let dy = yy as f32 + 0.5 - CY;
                if dx * dx + dy * dy > r2 {
                    self.buf[yy * W + xx] = c::black();
                }
            }
        }
    }
    pub fn glyph_blit(&mut self, x: i32, y: i32, rows: [u8; 7], scale: i32, c: u32) {
        for (ry, row) in rows.iter().enumerate() {
            for cx in 0..5 {
                if row & (1 << (4 - cx)) != 0 {
                    self.rect(x + cx * scale, y + ry as i32 * scale, scale, scale, c);
                }
            }
        }
    }
    /// Large text (scale 3 and up) in one of the alternative looks, chosen with font= in the
    /// settings: 1 dot matrix, 2 smoothed blocks, 3 seven-segment digits, 4 thin round strokes.
    /// All of them use the same 5x7 shapes and the same character box as the plain blocks.
    pub fn big_glyph(&mut self, x: i32, y: i32, ch: char, scale: i32, c: u32, font: u32) {
        let rows = glyph(ch);
        let lit = |cx: i32, ry: i32| cx >= 0 && cx < 5 && ry >= 0 && ry < 7 && rows[ry as usize] & (1 << (4 - cx)) != 0;
        let s = scale;
        match font {
            1 => {
                // dot matrix: a round dot per cell
                for ry in 0..7 {
                    for cx in 0..5 {
                        if lit(cx, ry) {
                            self.disc(x as f32 + (cx as f32 + 0.5) * s as f32 - 0.5, y as f32 + (ry as f32 + 0.5) * s as f32 - 0.5, s as f32 * 0.46, c);
                        }
                    }
                }
            }
            3 if ch.is_ascii_digit() || ch == '-' => {
                // seven segments in the same box: a top, g middle, d bottom, f/b upper, e/c lower
                let segs: u8 = match ch {
                    '0' => 0b0111111,
                    '1' => 0b0000110,
                    '2' => 0b1011011,
                    '3' => 0b1001111,
                    '4' => 0b1100110,
                    '5' => 0b1101101,
                    '6' => 0b1111101,
                    '7' => 0b0000111,
                    '8' => 0b1111111,
                    '9' => 0b1101111,
                    _ => 0b1000000,
                };
                let (w, h, th) = (5 * s, 7 * s, (s * 4 / 5).max(2));
                let half = (h - th) / 2;
                // horizontal bars are shortened and the vertical ones too, so the corners stay open
                let g = 1;
                let bars: [(i32, i32, i32, i32); 7] = [
                    (th + g, 0, w - 2 * th - 2 * g, th),            // a
                    (w - th, th + g, th, half - th - 2 * g),        // b
                    (w - th, half + th + g, th, half - th - 2 * g), // c
                    (th + g, h - th, w - 2 * th - 2 * g, th),       // d
                    (0, half + th + g, th, half - th - 2 * g),      // e
                    (0, th + g, th, half - th - 2 * g),             // f
                    (th + g, half, w - 2 * th - 2 * g, th),         // g
                ];
                for (i, (bx, by, bw, bh)) in bars.iter().enumerate() {
                    if segs & (1 << i) != 0 {
                        self.rect(x + bx, y + by, *bw, *bh, c);
                    }
                }
            }
            4 => {
                // thin round strokes: join the centres of neighbouring cells
                let w = (s as f32 * 0.5).max(1.5);
                let centre = |cx: i32, ry: i32| (x as f32 + (cx as f32 + 0.5) * s as f32 - 0.5, y as f32 + (ry as f32 + 0.5) * s as f32 - 0.5);
                let stroke = |fb: &mut Fb, a: (f32, f32), b: (f32, f32)| {
                    let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) as i32).max(1);
                    for i in 0..=n {
                        let t = i as f32 / n as f32;
                        fb.disc(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, w / 2.0, c);
                    }
                };
                for ry in 0..7 {
                    for cx in 0..5 {
                        if !lit(cx, ry) {
                            continue;
                        }
                        let a = centre(cx, ry);
                        stroke(self, a, a);
                        if lit(cx + 1, ry) {
                            stroke(self, a, centre(cx + 1, ry));
                        }
                        if lit(cx, ry + 1) {
                            stroke(self, a, centre(cx, ry + 1));
                        }
                        // diagonals only where no straight path joins the two cells
                        if lit(cx + 1, ry + 1) && !lit(cx + 1, ry) && !lit(cx, ry + 1) {
                            stroke(self, a, centre(cx + 1, ry + 1));
                        }
                        if lit(cx - 1, ry + 1) && !lit(cx - 1, ry) && !lit(cx, ry + 1) {
                            stroke(self, a, centre(cx - 1, ry + 1));
                        }
                    }
                }
            }
            _ => {
                // smoothed blocks: outer corners cut off, inner corners of diagonals filled in
                let q = (s + 1) / 2;
                for ry in 0..7 {
                    for cx in 0..5 {
                        let here = lit(cx, ry);
                        for py in 0..s {
                            for px in 0..s {
                                // which corner of the cell is this pixel in, if any
                                let corner = if px + py < q {
                                    Some((-1, -1))
                                } else if (s - 1 - px) + py < q {
                                    Some((1, -1))
                                } else if px + (s - 1 - py) < q {
                                    Some((-1, 1))
                                } else if (s - 1 - px) + (s - 1 - py) < q {
                                    Some((1, 1))
                                } else {
                                    None
                                };
                                let on = match (here, corner) {
                                    (true, None) => true,
                                    // a lit cell loses a corner that sticks out on its own
                                    (true, Some((dx, dy))) => lit(cx + dx, ry) || lit(cx, ry + dy) || lit(cx + dx, ry + dy),
                                    // an empty cell gets a corner that two lit neighbours share
                                    (false, Some((dx, dy))) => lit(cx + dx, ry) && lit(cx, ry + dy),
                                    (false, None) => false,
                                };
                                if on {
                                    self.put(x + cx * s + px, y + ry * s + py, c);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    pub fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: u32) {
        let mut cx = x;
        let font = BIG_FONT.load(Ordering::Relaxed);
        for ch in s.chars() {
            if scale >= 3 && font != 0 {
                self.big_glyph(cx, y, ch, scale, c, font);
            } else {
                self.glyph_blit(cx, y, glyph(ch), scale, c);
            }
            cx += 6 * scale;
        }
    }
    pub fn text_w(s: &str, scale: i32) -> i32 {
        s.chars().count() as i32 * 6 * scale - scale
    }
    pub fn text_center(&mut self, cx: i32, y: i32, s: &str, scale: i32, c: u32) {
        let w = Fb::text_w(s, scale);
        self.text(cx - w / 2, y, s, scale, c);
    }
    pub fn frame_decor(&mut self) {
        self.circle_line(CX, CY, 150.0, c::line());
        self.circle_line(CX, CY, 149.0, c::line());
        for &(dx, dy) in &[(0.0f32, -1.0f32), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
            for t in 0..10 {
                let r = 142.0 + t as f32;
                self.put((CX + dx * r) as i32, (CY + dy * r) as i32, c::accent());
            }
        }
    }
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            self.put(x, y, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    pub fn write_to(&self, f: &mut File) -> std::io::Result<()> {
        // Zero-copy: on a little-endian target the Vec<u32> (0xAARRGGBB) is
        // already laid out as B,G,R,A bytes = the fb's XRGB8888. No per-frame
        // allocation or conversion.
        let bytes =
            unsafe { std::slice::from_raw_parts(self.buf.as_ptr() as *const u8, self.buf.len() * 4) };
        f.seek(SeekFrom::Start(0))?;
        f.write_all(bytes)?;
        Ok(())
    }
}
// 5x7 pixel font, 7 rows of 5 bits (bit4 = leftmost column).
/// Look of large text: 0 blocks, 1 dots, 2 smoothed, 3 seven-segment digits, 4 thin strokes
/// (font= in /var/lib/j49-screen/settings).
pub static BIG_FONT: AtomicU32 = AtomicU32::new(2);
/// The glyphs of the built-in font, 5 wide and 7 high, one bit per pixel (bit 4 = left).
pub const BUILTIN_CHARS: &str = "0123456789ABCDEFGHIJKLMNOPRSTUVWYQXZ%:/.,-=+><";
pub fn builtin_glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10001, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b10001, 0b01110],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10101, 0b10011, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '%' => [0b11001, 0b11010, 0b00100, 0b01000, 0b10011, 0b10011, 0b00000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b10000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00110, 0b00100, 0b01000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        _ => [0; 7],
    }
}
// ---- fonts: glyphs from a file of the theme (tools/themes/fonts/<name>.font) ----
// A font file is text: a line "glyph <character>" (or "glyph U+00E9"), then seven rows of five
// characters, "#" for a lit pixel and "." for a dark one. A file only has to hold the glyphs it
// changes or adds; everything else comes from the built-in font. A font can add characters the
// built-in one lacks (accented letters, lower case): text is looked up as written first, then
// in upper case.
pub type Glyphs = std::collections::HashMap<char, [u8; 7]>;
pub static FONT: Mutex<Option<&'static Glyphs>> = Mutex::new(None);
pub const BUILTIN_FONTS: [(&str, &str); 1] = [("default", include_str!("../../themes/fonts/default.font"))];
pub fn parse_font(text: &str) -> Glyphs {
    let mut out = Glyphs::new();
    let mut lines = text.lines().map(|l| l.trim_end()).filter(|l| !l.starts_with("//") && !l.trim().is_empty());
    while let Some(l) = lines.next() {
        let Some(name) = l.strip_prefix("glyph ") else { continue };
        let name = name.trim();
        let ch = match name.strip_prefix("U+").and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
            Some(c) => c,
            None if name.chars().count() == 1 => name.chars().next().unwrap(),
            None => continue,
        };
        let mut rows = [0u8; 7];
        let mut ok = true;
        for row in rows.iter_mut() {
            let Some(r) = lines.next() else { ok = false; break };
            if r.starts_with("glyph ") {
                ok = false;
                break;
            }
            for (i, px) in r.chars().take(5).enumerate() {
                if px == '#' {
                    *row |= 0b10000 >> i;
                }
            }
        }
        if ok {
            out.insert(ch, rows);
        }
    }
    out
}
/// Choose a 5x7 font (<name>.font) for the dot-matrix text of a skin of your own; a name that
/// does not exist gives the built-in glyphs. (The Slint screen takes its fonts from the theme:
/// font_display= and font_text=.)
pub fn set_font(name: &str) {
    let text = find_file("themes/fonts", name, "font", &BUILTIN_FONTS);
    *FONT.lock().unwrap() = text.map(|t| &*Box::leak(Box::new(parse_font(&t)))).filter(|g| !g.is_empty());
}
pub fn glyph(ch: char) -> [u8; 7] {
    if let Some(font) = *FONT.lock().unwrap() {
        if let Some(g) = font.get(&ch).or_else(|| ch.to_uppercase().next().and_then(|u| font.get(&u))) {
            return *g;
        }
    }
    builtin_glyph(ch)
}
/// The built-in font as a font file (`j49-screen --dump-font`): the start of a font of your own.
pub fn dump_font() -> String {
    let mut out = String::from(
        "// The built-in font of j49-screen as a font file. Copy it, change glyphs, give it a name\n// ending in .font, and name it in a theme: font=<name>. A glyph is 5 wide and 7 high:\n// \"#\" is a lit pixel, \".\" a dark one. A file only has to hold the glyphs it changes or adds.\n",
    );
    for ch in BUILTIN_CHARS.chars() {
        out.push_str(&format!("\nglyph {ch}\n"));
        for row in builtin_glyph(ch) {
            out.push_str(&(0..5).map(|i| if row & (0b10000 >> i) != 0 { '#' } else { '.' }).collect::<String>());
            out.push('\n');
        }
    }
    out
}
// ---- live system probes (best effort; never panic) ----
pub fn read_trim(p: &str) -> Option<String> {
    let mut s = String::new();
    File::open(p).ok()?.read_to_string(&mut s).ok()?;
    Some(s.trim().to_string())
}
pub fn wlan_up() -> bool {
    read_trim("/sys/class/net/wlan0/operstate").map(|s| s == "up").unwrap_or(false)
}
/// The link works as j49-sleep last found it (the router answers ARP); true when it does not say.
pub fn router_ok() -> bool {
    std::fs::read_to_string("/run/j49-sleep.state").map(|s| !s.lines().any(|l| l == "net_ok=0")).unwrap_or(true)
}
pub const SIOCGIFADDR: libc::c_ulong = 0x8915;
pub fn iface_ip(name: &str) -> Option<String> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return None;
    }
    let mut ifr = [0u8; 64];
    for (i, &c) in name.as_bytes().iter().take(15).enumerate() {
        ifr[i] = c;
    }
    let r = unsafe { libc::ioctl(fd, SIOCGIFADDR as _, ifr.as_mut_ptr()) };
    unsafe { libc::close(fd) };
    if r < 0 {
        return None;
    }
    // sockaddr_in in the ifreq union: family(2) port(2) addr(4) -> addr at +20
    let o = &ifr[20..24];
    Some(format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3]))
}
// TWL4030 MADC (the ADC the stock Nest used for charge sensing).
pub fn madc(ch: &str) -> Option<i32> {
    read_trim(&format!("/sys/bus/iio/devices/iio:device0/{}", ch)).and_then(|s| s.parse().ok())
}
// Battery sense path (reverse-engineered from stock nlReadBatteryLevel in
// libnlapputils): the head-unit cell voltage is on TWL4030 MADC ADCIN0 behind a
// ~1:3 external divider. Stock reads the hwmon attr and does volts = raw*3/1000;
// on mainline the same pin is iio in_voltage0_input (mV at the pin), so
// VBAT_mV = in_voltage0_input * VBAT_DIV. VBAT_DIV is the divider ratio, left as
// a tunable constant (calibrate against a known charge state if the % looks off).
pub const VBAT_DIV: f32 = 3.0;
// Battery voltage in millivolts, or None if the channel reads implausibly.
pub fn batt_mv() -> Option<i32> {
    let pin = madc("in_voltage0_input")?;
    let mv = (pin as f32 * VBAT_DIV) as i32;
    if (2800..=4400).contains(&mv) {
        Some(mv)
    } else {
        None
    }
}
pub fn uptime_str() -> String {
    if let Some(s) = read_trim("/proc/uptime") {
        if let Some(secs) = s.split('.').next().and_then(|x| x.parse::<u64>().ok()) {
            return format!("UP {}H{:02}M", secs / 3600, (secs % 3600) / 60);
        }
    }
    "UP -".into()
}
// Latest backplate SHT20 reading: (temperature in C, relative humidity in %), if fresh (< 15 min).
pub fn sht20() -> Option<(f32, f32)> {
    let s = std::fs::read_to_string("/run/bpd/sht20").ok()?;
    let (mut t, mut rh, mut at) = (None, None, 0u64);
    for l in s.lines() {
        if let Some((k, v)) = l.split_once('=') {
            match k {
                "temp" => t = v.parse::<f32>().ok(),
                "rh" => rh = v.parse::<f32>().ok(),
                "t" => at = v.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now > at + 900 {
        return None;
    }
    Some((t?, rh?))
}
// "key=value" lines of a small bpd state file, if it was written less than `max_age` s ago.
pub fn bpd_file(name: &str, max_age: u64) -> Option<std::collections::HashMap<String, u64>> {
    let s = std::fs::read_to_string(format!("/run/bpd/{}", name)).ok()?;
    let m: std::collections::HashMap<String, u64> = s
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter_map(|(k, v)| v.trim().parse::<u64>().ok().map(|n| (k.to_string(), n)))
        .collect();
    if unix_now() > m.get("t").copied().unwrap_or(0) + max_age {
        return None;
    }
    Some(m)
}
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
// Turning the ring changes the target; it lights up for a few seconds after a turn.
/// Local date and time: (weekday 0 = Monday, day, month 0 = January, hour, minute). The system
/// clock runs on UTC; the zone is tz= of the thermostat file, as for the schedule in bpd.
pub fn local_now() -> Option<(usize, i32, usize, i32, i32)> {
    const DEFAULT_TZ: &str = "CET-1CEST,M3.5.0,M10.5.0/3";
    static TZ_SET: Mutex<String> = Mutex::new(String::new());
    let tz = std::fs::read_to_string(THERMOSTAT_FILE)
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("tz=").map(|v| v.trim().to_string())))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_TZ.to_string());
    extern "C" {
        fn tzset();
    }
    let mut cur = TZ_SET.lock().unwrap();
    if *cur != tz {
        std::env::set_var("TZ", &tz);
        unsafe { tzset() };
        *cur = tz;
    }
    let now = unix_now() as libc::time_t;
    // before the clock was set (no network yet) there is no date worth showing
    if now < 1_600_000_000 {
        return None;
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
        return None;
    }
    Some((((tm.tm_wday + 6) % 7) as usize, tm.tm_mday, tm.tm_mon as usize, tm.tm_hour, tm.tm_min))
}
pub static RING_TOTAL: AtomicI32 = AtomicI32::new(0);
// Installer progress, written by the installer init (busybox sh) as simple
// KEY=VALUE lines and re-read every frame:
//   PHASE=erase|write|verify|done|error   (missing/other = waiting for host)
//   PCT=0..100   TARGET=SPL0+SPL1   INFO=0X40000 1.5 MB   CODE=E3 CONTROLE
#[derive(Clone)]
pub struct InstallState {
    pub phase: String,
    pub pct: f32,
    pub target: String,
    pub info: String,
    pub code: String,
}
impl Default for InstallState {
    fn default() -> Self {
        InstallState {
            phase: "wait".into(),
            pct: 0.0,
            target: String::new(),
            info: String::new(),
            code: String::new(),
        }
    }
}
pub fn read_install_state(path: &str) -> InstallState {
    let mut st = InstallState::default();
    let Ok(s) = std::fs::read_to_string(path) else { return st };
    for line in s.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "PHASE" => st.phase = v.to_string(),
            "PCT" => st.pct = v.parse::<f32>().unwrap_or(0.0).clamp(0.0, 100.0),
            "TARGET" => st.target = v.to_string(),
            "INFO" => st.info = v.to_string(),
            "CODE" => st.code = v.to_string(),
            _ => {}
        }
    }
    st
}
// ---- web login: j49-web asks, somebody at the device answers with the ring ----
// j49-web writes /run/j49-web/pending (code=, ip=, t=) when a browser wants to log in. This
// screen shows the same code the browser shows; turning the ring picks WEIGEREN or TOESTAAN
// (it starts on WEIGEREN, so a stray click refuses), a click writes /run/j49-web/answer.
pub const WEB_PENDING: &str = "/run/j49-web/pending";
pub const WEB_ANSWER: &str = "/run/j49-web/answer";
pub const WEB_LOGIN_SECS: u64 = 60;
pub static CONFIRM: Mutex<Option<(String, String, u64)>> = Mutex::new(None); // code, address, asked at
pub static CONFIRM_DONE: Mutex<String> = Mutex::new(String::new()); // code that was answered already
pub static CONFIRM_YES: AtomicBool = AtomicBool::new(false);
pub fn spawn_web_confirm() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(400));
        let mut code = String::new();
        let mut ip = String::new();
        let mut at = 0u64;
        if let Ok(s) = std::fs::read_to_string(WEB_PENDING) {
            for l in s.lines() {
                match l.split_once('=') {
                    Some(("code", v)) => code = v.trim().chars().filter(|c| c.is_ascii_digit()).take(6).collect(),
                    Some(("ip", v)) => ip = v.trim().chars().filter(|c| c.is_ascii_hexdigit() || *c == '.' || *c == ':').take(24).collect(),
                    Some(("t", v)) => at = v.trim().parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        let live = !code.is_empty() && unix_now() <= at + WEB_LOGIN_SECS && *CONFIRM_DONE.lock().unwrap() != code;
        let mut c = CONFIRM.lock().unwrap();
        if live {
            if c.as_ref().map(|x| x.0 != code).unwrap_or(true) {
                *c = Some((code, ip, at));
                drop(c);
                CONFIRM_YES.store(false, Ordering::Relaxed);
                PAGE_REQ.store(5, Ordering::Relaxed);
                piezo_beep(1800.0, 60);
                piezo_beep(2400.0, 90);
            }
            WAKE.fetch_add(1, Ordering::Relaxed);
                wake_frame(); // stay lit while the question is open
        } else if c.take().is_some() {
            // withdrawn, timed out or answered: back to the dial
            WANT_HOME.store(true, Ordering::Relaxed);
        }
    });
}
pub fn web_answer(ok: bool) {
    let Some((code, _, _)) = CONFIRM.lock().unwrap().take() else { return };
    let _ = std::fs::create_dir_all("/run/j49-web");
    let tmp = format!("{WEB_ANSWER}.tmp");
    if std::fs::write(&tmp, format!("code={code}\nok={}\n", ok as u8)).is_ok() {
        let _ = std::fs::rename(&tmp, WEB_ANSWER);
    }
    *CONFIRM_DONE.lock().unwrap() = code;
}
pub const CLICK_HZ: f32 = 2000.0;
pub fn piezo_click() {
    piezo_beep(CLICK_HZ, 6);
}
// ---- settings: backlight level + piezo volume, adjusted on the settings page ----
// brightness = lm3530 level 10..=120 (hardware max 120); volume 0..=10 (0 = silent).
pub static BRIGHT: AtomicU32 = AtomicU32::new(100);
pub static VOLUME: AtomicU32 = AtomicU32::new(5);
pub static WIFI: AtomicBool = AtomicBool::new(true); // WiFi radio wanted on
pub const SETTINGS_DIR: &str = "/var/lib/j49-screen";
// ---- thermostat: mode, setpoint and sensor correction, shared with bpd through a file ----
// /var/lib/j49/thermostat ("mode=heat|off", "setpoint=20.5", "offset=-2.0"). j49-screen writes it
// when the ring changes something; bpd reads it and does the actual control. The offset is added
// to the SHT20 reading: the head unit warms the sensor (about +3 C measured while it never sleeps).
pub static SETPOINT_X10: AtomicI32 = AtomicI32::new(200); // 20.0 C
pub static HEAT_MODE: AtomicBool = AtomicBool::new(false); // the mode is not off (heat, cool or auto)
/// The mode: MODE_OFF, MODE_HEAT, MODE_COOL, MODE_AUTO (docs/hvac.md).
pub static HVAC_MODE: AtomicU32 = AtomicU32::new(MODE_OFF);
pub const MODE_OFF: u32 = 0;
pub const MODE_HEAT: u32 = 1;
pub const MODE_COOL: u32 = 2;
pub const MODE_AUTO: u32 = 3;
pub const MODE_NAMES: [&str; 4] = ["off", "heat", "cool", "auto"];
/// The modes the equipment allows, one bit per mode (bpd writes them to /run/bpd/hvac): off and
/// heat until bpd says more (the EU backplate with the Heat Link heats only).
pub static HVAC_MODES: AtomicU32 = AtomicU32::new(0b0011);
/// The cool target (mode cool, and the upper target of mode auto), in tenths.
pub static COOL_X10: AtomicI32 = AtomicI32::new(240);
/// Cooling over MQTT (cool_virtual): a backplate that cannot cool still offers cool and auto;
/// the thermostat decides when it would cool and reports it, nothing is switched (docs/hvac.md).
pub static COOL_VIRTUAL: AtomicBool = AtomicBool::new(false);
/// In mode auto the cool target stays this far above the heat target (tenths; bpd: AUTO_GAP).
pub const AUTO_GAP_X10: i32 = 15;
fn set_mode(m: u32) {
    HVAC_MODE.store(m, Ordering::Relaxed);
    HEAT_MODE.store(m != MODE_OFF, Ordering::Relaxed);
}
/// The next mode the equipment allows, after the one there is.
pub fn next_mode() -> u32 {
    let (cur, allowed) = (HVAC_MODE.load(Ordering::Relaxed), HVAC_MODES.load(Ordering::Relaxed) | 1);
    (1..=4).map(|i| (cur + i) % 4).find(|m| allowed & (1 << m) != 0).unwrap_or(MODE_OFF)
}
pub static OFFSET_X10: AtomicI32 = AtomicI32::new(-20); // -2.0, the same default as bpd and the web page
pub static FROST_X10: AtomicI32 = AtomicI32::new(50); // frost protection threshold, 0 = off (bpd acts on it)
pub static AWAY: AtomicBool = AtomicBool::new(false); // nobody home: bpd aims for AWAY_X10 instead of the setpoint
pub static AWAY_X10: AtomicI32 = AtomicI32::new(150);
pub static WIFI_LINK: AtomicI32 = AtomicI32::new(1); // 0 = WiFi off, 1 = connecting, 2 = connected (for the antenna)
pub static WIFI_BARS: AtomicI32 = AtomicI32::new(3); // signal strength 1..3
/// Signal level of wlan0 in dBm, from /proc/net/wireless.
pub fn wifi_dbm() -> Option<i32> {
    let s = std::fs::read_to_string("/proc/net/wireless").ok()?;
    let l = s.lines().find(|l| l.trim_start().starts_with("wlan0:"))?;
    l.split_whitespace().nth(3)?.trim_end_matches('.').parse().ok()
}
pub static SCHEDULE_ON: AtomicBool = AtomicBool::new(false); // follow /var/lib/j49/schedule (bpd acts on it)
pub const SCHEDULE_FILE: &str = "/var/lib/j49/schedule";
// Written when the schedule is switched on for the first time; meant to be edited.
pub const SCHEDULE_DEFAULT: &str = "# Schema: <dagen> <uu:mm> <temperatuur>\n# dagen: ma di wo do vr za zo, bereik ma-vr, lijst za,zo, of dagelijks\nma-vr 06:30 20.0\nma-vr 08:30 17.0\nma-vr 17:00 20.5\nma-vr 22:30 16.0\nza,zo 08:00 20.5\nza,zo 23:00 16.0\n";
pub static SP_TOUCHED: AtomicU64 = AtomicU64::new(0); // unix time the setpoint was last turned
pub const THERMOSTAT_FILE: &str = "/var/lib/j49/thermostat";
pub const SETPOINT_MIN_X10: i32 = 90;
pub const SETPOINT_MAX_X10: i32 = 320;
pub fn load_thermostat() {
    let Some(s) = read_pending(THERMOSTAT_FILE) else { return }; // what waits to be written counts
    for l in s.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "mode" => set_mode(MODE_NAMES.iter().position(|n| *n == v || (v == "heat_cool" && *n == "auto")).unwrap_or(0) as u32),
            "cool_virtual" => COOL_VIRTUAL.store(v == "on", Ordering::Relaxed),
            "cool_setpoint" => {
                if let Ok(f) = v.parse::<f32>() {
                    COOL_X10.store(((f * 10.0).round() as i32).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10), Ordering::Relaxed)
                }
            }
            "setpoint" => {
                if let Ok(f) = v.parse::<f32>() {
                    SETPOINT_X10.store(((f * 10.0).round() as i32).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10), Ordering::Relaxed)
                }
            }
            "offset" => {
                if let Ok(f) = v.parse::<f32>() {
                    OFFSET_X10.store(((f * 10.0).round() as i32).clamp(-100, 100), Ordering::Relaxed)
                }
            }
            "frost" => {
                if let Ok(f) = v.parse::<f32>() {
                    FROST_X10.store(((f * 10.0).round() as i32).clamp(0, 120), Ordering::Relaxed)
                }
            }
            "schedule" => SCHEDULE_ON.store(v == "on", Ordering::Relaxed),
            "away" => AWAY.store(v == "on", Ordering::Relaxed),
            "away_temp" => {
                if let Ok(f) = v.parse::<f32>() {
                    AWAY_X10.store(((f * 10.0).round() as i32).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10), Ordering::Relaxed)
                }
            }
            _ => {}
        }
    }
}
// ---- writing files: never in the threads of the screen and the ring ----
// The screen and the ring only hand the newest content of a file to a writer thread and go on:
// one place per file (a newer content replaces one that was not written yet), written when the
// file has had no new content for a while. A write to the flash memory can take tens of
// milliseconds, and the programs that read these files (bpd, j49-mqtt, the web page) react to
// each write; with the ring turning that was a write at every half degree.
const WRITE_QUIET: Duration = Duration::from_millis(500);
static PENDING: Mutex<Option<std::collections::HashMap<String, (String, std::time::Instant)>>> = Mutex::new(None);
static PENDING_CV: std::sync::Condvar = std::sync::Condvar::new();
fn write_now(path: &str, body: &str) {
    if let Some(dir) = Path::new(path).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = format!("{path}.tmp");
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}
/// Hand the newest content of a file to the writer thread.
pub fn write_later(path: &str, body: String) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| loop {
            let mut g = PENDING.lock().unwrap();
            let map = g.get_or_insert_with(Default::default);
            let now = std::time::Instant::now();
            let due: Vec<String> = map.iter().filter(|(_, (_, t))| now.duration_since(*t) >= WRITE_QUIET).map(|(k, _)| k.clone()).collect();
            if due.is_empty() {
                let wait = map.values().map(|(_, t)| WRITE_QUIET.saturating_sub(now.duration_since(*t))).min().unwrap_or(Duration::from_secs(3600));
                let _ = PENDING_CV.wait_timeout(g, wait).unwrap();
                continue;
            }
            let work: Vec<(String, String)> = due.into_iter().filter_map(|k| map.remove(&k).map(|(b, _)| (k, b))).collect();
            drop(g);
            for (path, body) in work {
                write_now(&path, &body);
            }
        });
    });
    PENDING.lock().unwrap().get_or_insert_with(Default::default).insert(path.to_string(), (body, std::time::Instant::now()));
    PENDING_CV.notify_all();
}
/// Write what is waiting now (before a restart).
pub fn flush_writes() {
    let work: Vec<(String, String)> = PENDING.lock().unwrap().get_or_insert_with(Default::default).drain().map(|(k, (b, _))| (k, b)).collect();
    for (path, body) in work {
        write_now(&path, &body);
    }
}
/// The content of a file as it will be: what waits to be written, else what is on the flash.
fn read_pending(path: &str) -> Option<String> {
    if let Some((b, _)) = PENDING.lock().unwrap().get_or_insert_with(Default::default).get(path) {
        return Some(b.clone());
    }
    std::fs::read_to_string(path).ok()
}
pub fn save_thermostat() {
    // our keys, in a fixed order; every other line of the file (tz=, things Home Assistant adds)
    // is kept as it is
    let mine = [
        ("mode", MODE_NAMES[HVAC_MODE.load(Ordering::Relaxed) as usize % 4].to_string()),
        ("cool_setpoint", format!("{:.1}", COOL_X10.load(Ordering::Relaxed) as f32 / 10.0)),
        ("cool_virtual", if COOL_VIRTUAL.load(Ordering::Relaxed) { "on".to_string() } else { "off".to_string() }),
        ("setpoint", format!("{:.1}", SETPOINT_X10.load(Ordering::Relaxed) as f32 / 10.0)),
        ("offset", format!("{:.1}", OFFSET_X10.load(Ordering::Relaxed) as f32 / 10.0)),
        ("frost", format!("{:.1}", FROST_X10.load(Ordering::Relaxed) as f32 / 10.0)),
        ("schedule", if SCHEDULE_ON.load(Ordering::Relaxed) { "on".to_string() } else { "off".to_string() }),
        ("away", if AWAY.load(Ordering::Relaxed) { "on".to_string() } else { "off".to_string() }),
    ];
    let mut body = String::new();
    for (k, v) in &mine {
        body.push_str(&format!("{k}={v}\n"));
    }
    if let Some(old) = read_pending(THERMOSTAT_FILE) {
        for l in old.lines() {
            let key = l.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
            if !l.trim().is_empty() && !mine.iter().any(|(k, _)| *k == key) {
                body.push_str(l);
                body.push('\n');
            }
        }
    }
    write_later(THERMOSTAT_FILE, body);
}
/// Room temperature for display and control: SHT20 reading plus the correction.
pub fn room_temp() -> Option<(f32, f32)> {
    sht20().map(|(t, rh)| (t + OFFSET_X10.load(Ordering::Relaxed) as f32 / 10.0, rh))
}
// Soft-block or unblock every WLAN radio: one struct rfkill_event written to /dev/rfkill
// (idx u32, type u8 = RFKILL_TYPE_WLAN 1, op u8 = RFKILL_OP_CHANGE_ALL 3, soft u8, hard u8).
pub fn rfkill_wlan(block: bool) {
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open("/dev/rfkill") {
        let _ = f.write_all(&[0, 0, 0, 0, 1, 3, block as u8, 0]);
    }
}
// Apply the WiFi setting. Runs in its own thread: systemctl can take seconds.
pub fn wifi_apply(on: bool) {
    std::thread::spawn(move || {
        let run = |args: &[&str]| {
            let _ = std::process::Command::new(args[0]).args(&args[1..]).status();
        };
        if on {
            rfkill_wlan(false);
            run(&["ip", "link", "set", "wlan0", "up"]);
            run(&["systemctl", "reset-failed", "wpa_supplicant@wlan0"]);
            run(&["systemctl", "restart", "wpa_supplicant@wlan0"]);
            // networkd must notice the link again and ask for a new DHCP lease
            run(&["systemctl", "restart", "systemd-networkd"]);
        } else {
            run(&["systemctl", "stop", "wpa_supplicant@wlan0"]);
            run(&["ip", "link", "set", "wlan0", "down"]);
            rfkill_wlan(true);
        }
    });
}
// ---- device piezo: GPT11 PWM on gpmc_ncs6 + PIEZO_N (GPIO 58) low, volume = duty cycle ----
// This is what the stock firmware does (stock pad dump: gpmc_ncs6 = gpt11_pwm_evt, mode 3;
// gpio-58 DIAMOND_GPIO_PIEZO_N output, high when idle). The tone is the PWM; PIEZO_N must be low
// while it sounds. The mainline DT (GPT8 on the PIEZO_N pad) drives the wrong pin and stays silent,
// so the app programs the hardware through /dev/mem. A piezo gets quieter as the duty falls below
// 50 %. Registers (OMAP3430 TRM): padconf 0x480020b8 (ncs6 = upper half) / 0x480020bc (ncs7 = lower
// half), GPIO2 0x49050000 (OE 0x34, CLEARDATAOUT 0x90, SETDATAOUT 0x94), GPT11 0x48088000
// (TCLR 0x24, TCRR 0x28, TLDR 0x2c, TMAR 0x38), CM_CORE 0x48004a00/10/40, CM_PER 0x48005000/10.
pub struct PiezoHw {
    pub gpt: *mut u32,
    pub gpio: *mut u32,
    pub tick_hz: f32,
    pub running: bool,
}
unsafe impl Send for PiezoHw {}
pub static PIEZO: Mutex<Option<PiezoHw>> = Mutex::new(None);
pub static PIEZO_INIT: std::sync::Once = std::sync::Once::new();
unsafe fn map_phys(fd: i32, phys: usize) -> *mut u32 {
    let p = libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, phys as libc::off_t);
    if p == libc::MAP_FAILED { std::ptr::null_mut() } else { p as *mut u32 }
}
unsafe fn rd(base: *mut u32, off: usize) -> u32 {
    std::ptr::read_volatile(base.add(off / 4))
}
unsafe fn wr(base: *mut u32, off: usize, v: u32) {
    std::ptr::write_volatile(base.add(off / 4), v)
}
pub fn piezo_hw_init() -> Option<PiezoHw> {
    let f = OpenOptions::new().read(true).write(true).open("/dev/mem").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        let pad = map_phys(fd, 0x4800_2000);
        let cmc = map_phys(fd, 0x4800_4000);
        let cmp = map_phys(fd, 0x4800_5000);
        let gpio = map_phys(fd, 0x4905_0000);
        let gpt = map_phys(fd, 0x4808_8000);
        if pad.is_null() || cmc.is_null() || cmp.is_null() || gpio.is_null() || gpt.is_null() {
            return None;
        }
        // module clocks: GPT11 (CORE bit 12) and GPIO2 (PER bit 13); the kernel gates both when unused
        wr(cmc, 0xa00, rd(cmc, 0xa00) | (1 << 12));
        wr(cmc, 0xa10, rd(cmc, 0xa10) | (1 << 12));
        wr(cmp, 0x000, rd(cmp, 0x000) | (1 << 13));
        wr(cmp, 0x010, rd(cmp, 0x010) | (1 << 13));
        // GPT11 on the system clock (CLKSEL_CORE bit 7) instead of 32 kHz: fine duty steps
        wr(cmc, 0xa40, rd(cmc, 0xa40) | (1 << 7));
        // pads: ncs6 -> mode 3 (gpt11_pwm_evt, output); ncs7 -> mode 4 (gpio_58, output)
        wr(pad, 0xb8, (rd(pad, 0xb8) & 0x0000_ffff) | 0x0003_0000);
        wr(pad, 0xbc, (rd(pad, 0xbc) & 0xffff_0000) | 0x0000_0004);
        // gpio_58 is the enable input of the piezo driver, active low (stock kernel:
        // DIAMOND_GPIO_PIEZO_NENABLE), NOT the second leg of the piezo: it cannot be driven in
        // antiphase to get more volume. The signal is GPT11's PWM alone (stock: pwm-beeper, which
        // uses a 50 % duty cycle), so volume 10 here is as loud as stock. Output, idle high.
        wr(gpio, 0x34, rd(gpio, 0x34) & !(1 << 26));
        wr(gpio, 0x94, 1 << 26);
        // measure the timer tick rate (system clock: 12/13/19.2/26/38.4 MHz depending on the board)
        wr(gpt, 0x24, 0);
        wr(gpt, 0x2c, 0);
        wr(gpt, 0x28, 0);
        wr(gpt, 0x24, 0x3); // ST | AR, free running
        let t0 = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        let ticks = rd(gpt, 0x28);
        let el = t0.elapsed().as_secs_f32();
        wr(gpt, 0x24, 0);
        let hz = ticks as f32 / el;
        if !(1.0e6..=6.0e7).contains(&hz) {
            return None;
        }
        std::mem::forget(f); // keep the mappings valid
        Some(PiezoHw { gpt, gpio, tick_hz: hz, running: false })
    }
}
pub fn piezo_ok() -> bool {
    PIEZO_INIT.call_once(|| {
        *PIEZO.lock().unwrap() = piezo_hw_init();
    });
    PIEZO.lock().unwrap().is_some()
}
// hz <= 0 or volume 0: off.
pub fn piezo_tone(hz: f32) {
    if !piezo_ok() {
        return;
    }
    let mut g = PIEZO.lock().unwrap();
    let h = match g.as_mut() { Some(h) => h, None => return };
    let vol = VOLUME.load(Ordering::Relaxed);
    unsafe {
        if hz < 50.0 || vol == 0 {
            wr(h.gpt, 0x24, 0);
            wr(h.gpio, 0x94, 1 << 26); // nENABLE high = driver off
            h.running = false;
            return;
        }
        let period = ((h.tick_hz / hz) as u32).max(8);
        let frac = (0.5 * (vol as f32 / 10.0).powi(2)).max(0.02);
        let duty = ((period as f32 * frac) as u32).clamp(1, period - 1);
        let ldr = 0u32.wrapping_sub(period);
        wr(h.gpio, 0x90, 1 << 26); // nENABLE low = driver on
        wr(h.gpt, 0x2c, ldr);
        wr(h.gpt, 0x38, ldr.wrapping_add(duty));
        if !h.running {
            wr(h.gpt, 0x28, ldr);
            // ST | AR | CE | trigger on overflow+match | toggle: PWM on the pin
            wr(h.gpt, 0x24, 0x1843);
            h.running = true;
        }
    }
}
/// A beep, played by a thread of its own: the caller does not wait (the ring thread waited
/// 20 ms at every step). Beeps that come quickly after each other are played in order.
pub fn piezo_beep(hz: f32, ms: u64) {
    static TX: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<(f32, u64)>>> = std::sync::OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(f32, u64)>();
        std::thread::spawn(move || {
            for (hz, ms) in rx {
                piezo_tone(hz);
                std::thread::sleep(Duration::from_millis(ms));
                piezo_tone(0.0);
            }
        });
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send((hz, ms));
}
// say() wakes the panel and shows the home page: the main loop consumes these.
pub static WAKE: AtomicU64 = AtomicU64::new(0);
pub static WANT_HOME: AtomicBool = AtomicBool::new(false);
pub static SLEEP_NOW: AtomicBool = AtomicBool::new(false);
pub static PAGE_REQ: AtomicU32 = AtomicU32::new(u32::MAX); // page asked for over the FIFO (MAX = none)
pub static ASLEEP: AtomicBool = AtomicBool::new(false); // the panel is in idle (backlight off)
// Control FIFO /run/j49-screen.fifo, one command per line:
//   tune <name>  play a tune, or a melody in RTTTL
//   page <n>     show a page
//   wake         panel on until the idle timeout
//   sleep        panel off now
// e.g. `echo "tune ding" > /run/j49-screen.fifo`
pub const CTRL_FIFO: &str = "/run/j49-screen.fifo";
// Wake the panel when the backplate's PIR sees motion. bpd writes /run/bpd/pir about once a
// second; `motion_t` is the unix time of the last reading at or above its motion threshold.
pub fn spawn_motion_wake() {
    std::thread::spawn(|| {
        let mut seen = 0u64;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let Some(m) = bpd_file("pir", 10) else { continue };
            let mt = m.get("motion_t").copied().unwrap_or(0);
            if mt > seen {
                // the first reading after start only sets the baseline
                if seen != 0 {
                    WAKE.fetch_add(1, Ordering::Relaxed);
                wake_frame();
                }
                seen = mt;
            }
        }
    });
}
// ---- tunes on the piezo ----
// "tune <name>" plays one of these, "tune <RTTTL>" any melody in the ringtone text format
// (name:d=<default length>,o=<default octave>,b=<beats per minute>:<notes>). The tunes here are
// our own little arpeggios.
pub const TUNES: [(&str, &str); 34] = [
    ("ding", "ding:d=8,o=6,b=180:e,4c7"),
    ("done", "done:d=8,o=5,b=160:c,e,g,4c6"),
    ("happy", "happy:d=8,o=5,b=180:g,c6,e6,g6,e6,4g6"),
    ("alarm", "alarm:d=8,o=6,b=200:a,p,a,p,a,p,2a"),
    ("sleep", "sleep:d=4,o=5,b=100:g,e,2c"),
    // Melodies in the public domain (traditional or long out of copyright), written out by us
    // an octave up, where the piezo is loudest.
    ("ode", "ode:d=4,o=6,b=150:e,e,f,g,g,f,e,d,c,c,d,e,e.,8d,2d,e,e,f,g,g,f,e,d,c,c,d,e,d.,8c,2c"),
    ("elise", "elise:d=8,o=6,b=125:e7,d#7,e7,d#7,e7,b,d7,c7,4a,p,c,e,a,4b,p,e,g#,b,4c7,p,e,e7,d#7,e7,d#7,e7,b,d7,c7,4a,p,c,e,a,4b,p,e,c7,b,4a"),
    ("nachtmusik", "nachtmusik:d=8,o=6,b=140:4g,p,d,4g,p,d,g,d,g,b,4d7,p,4c7,p,a,4c7,p,a,c7,a,f#,a,4d"),
    ("toccata", "toccata:d=16,o=6,b=80:a,g,2a,p,g,f,e,d,4c#,2d"),
    ("mountainking", "mountainking:d=8,o=6,b=150:a5,b5,c,d,e,c,4e,d#,b5,4d#,d,a#5,4d,a5,b5,c,d,e,c,e,a,g,e,c,e,2g"),
    ("frerejacques", "frerejacques:d=4,o=6,b=150:c,d,e,c,c,d,e,c,e,f,2g,e,f,2g,8g,8a,8g,8f,e,c,8g,8a,8g,8f,e,c,c,g5,2c,c,g5,2c"),
    ("twinkle", "twinkle:d=4,o=6,b=150:c,c,g,g,a,a,2g,f,f,e,e,d,d,2c,g,g,f,f,e,e,2d,g,g,f,f,e,e,2d,c,c,g,g,a,a,2g,f,f,e,e,d,d,2c"),
    ("birthday", "birthday:d=4,o=6,b=120:8c,8c,d,c,f,2e,8c,8c,d,c,g,2f,8c,8c,c7,a,f,e,d,8a#,8a#,a,f,g,2f"),
    ("jinglebells", "jinglebells:d=4,o=6,b=190:e,e,2e,e,e,2e,e,g,c.,8d,1e,f,f,f.,8f,f,e,e,8e,8e,e,d,d,e,2d,2g"),    ("cancan", "cancan:d=8,o=6,b=160:4c,d,f,e,d,4g,4g,g,a,e,f,4d,4d,d,f,e,d,c,c7,b,a,g,f,e,d,4c,d,f,e,d,4g,4g,g,a,e,f,4d,4d,d,f,e,d,c,g,d,e,4c"),
    ("tell", "tell:d=16,o=6,b=120:c,c,8c,c,c,8c,c,c,f,8g,8a,c,c,8c,c,c,f,a,a,8g,8e,8c,c,c,8c,c,c,8c,c,c,f,8g,8a,f,a,4c7,a#,a,g,8f,8a,8f"),
    ("fifth", "fifth:d=8,o=6,b=110:g,g,g,2d#,p,f,f,f,2d"),
    ("turkishmarch", "turkishmarch:d=16,o=6,b=110:b5,a5,g#5,a5,8c,p,d,c,b5,c,8e,p,f,e,d#,e,b,a,g#,a,b,a,g#,a,4c7,8a,8c7,8b,8a,8g,8a,8b,8a,8g,8a,8b,8a,8g,8f#,4e"),
    ("spring", "spring:d=8,o=6,b=110:c,4e,4e,4e,d,c,4g.,g,f,4e,4e,4e,d,c,4g.,g,f,4e,f,g,4f,4e,2d"),
    ("canon", "canon:d=4,o=6,b=100:f#7,e7,d7,c#7,b,a,b,c#7,d7,c#7,b,a,g,f#,g,e"),
    ("weddingmarch", "weddingmarch:d=4,o=6,b=100:c,f.,8f,2f,c,g.,8e,2f"),
    ("silentnight", "silentnight:d=4,o=6,b=100:g.,8a,g,2e.,g.,8a,g,2e.,2d7,d7,2b.,2c7,c7,2g."),
    ("tannenbaum", "tannenbaum:d=4,o=6,b=110:c,8f.,16f,f.,8g,8a.,16a,a.,8a,8g,8a,a#,e,g,2f"),
    ("ducklings", "ducklings:d=4,o=6,b=120:c,d,e,f,2g,2g,a,a,a,a,1g,a,a,a,a,1g,f,f,f,f,2e,2e,d,d,d,d,1c"),
    ("auldlangsyne", "auldlangsyne:d=4,o=6,b=110:c,f.,8f,f,a,g.,8f,g,a,f.,8f,a,c7,2d7.,d7,c7.,8a,a,f,g.,8f,g,a,f.,8d,d,c,2f."),
    ("yankee", "yankee:d=8,o=6,b=150:c,c,d,e,c,e,4d,c,c,d,e,4c,4b5,c,c,d,e,f,e,d,c,b5,g5,a5,b5,4c,4c"),
    ("entertainer", "entertainer:d=8,o=6,b=140:d,d#,e,4c7,e,4c7,e,2c7,c7,d7,d#7,e7,c7,d7,4e7,b,4d7,2c7"),
    ("taps", "taps:d=4,o=6,b=70:8g5,8g5,2c,8g5,8c,2e,8g5,8c,8e,8g5,8c,8e,8g5,8c,2e,8c,8e,2g,8e,8c,2g5,8g5,8g5,2c"),
    ("greensleeves", "greensleeves:d=4,o=6,b=140:a5,2c,d,e.,8f,e,2d,b5,g5.,8a5,b5,2c,a5,a5.,8g#5,a5,2b5,g#5,2e5"),
    ("susanna", "susanna:d=8,o=6,b=140:c,d,4e,4g,4g.,a,4g,4e,4c.,d,4e,4e,4d,4c,2d"),
    ("marylamb", "marylamb:d=4,o=6,b=140:e,d,c,d,e,e,2e,d,d,2d,e,g,2g,e,d,c,d,e,e,e,e,d,d,e,d,1c"),
    ("londonbridge", "londonbridge:d=4,o=6,b=140:g.,8a,g,f,e,f,2g,d,e,2f,e,f,2g,g.,8a,g,f,e,f,2g,2d,2g,e,2c."),
    ("saints", "saints:d=4,o=6,b=160:c,e,f,1g,p,c,e,f,1g,p,c,e,f,2g,2e,2c,2e,1d"),
    ("charge", "charge:d=8,o=6,b=180:g5,c,e,4g,e,2g"),
];
/// Parse RTTTL into (frequency in Hz, 0 = pause; length in ms). None when it is not RTTTL.
pub fn parse_rtttl(text: &str) -> Option<Vec<(f32, u64)>> {
    let mut parts = text.splitn(3, ':');
    let (_name, defs, notes) = (parts.next()?, parts.next()?, parts.next()?);
    let (mut d, mut o, mut b) = (4u32, 6i32, 63u32);
    for kv in defs.split(',') {
        let (k, v) = kv.trim().split_once('=')?;
        match k.trim() {
            "d" => d = v.trim().parse().ok()?,
            "o" => o = v.trim().parse().ok()?,
            "b" => b = v.trim().parse().ok()?,
            _ => {}
        }
    }
    if !(1..=64).contains(&d) || !(20..=900).contains(&b) {
        return None;
    }
    let whole = 240_000.0 / b as f32; // ms of a whole note
    let mut out = Vec::new();
    for n in notes.split(',') {
        let n = n.trim().to_ascii_lowercase();
        if n.is_empty() {
            continue;
        }
        let digits = n.chars().take_while(|c| c.is_ascii_digit()).count();
        let len: u32 = if digits > 0 { n[..digits].parse().ok()? } else { d };
        let mut rest = n[digits..].chars().peekable();
        let semis = match rest.next()? {
            'c' => 0,
            'd' => 2,
            'e' => 4,
            'f' => 5,
            'g' => 7,
            'a' => 9,
            'b' | 'h' => 11,
            'p' => -1,
            _ => return None,
        };
        let mut sharp = 0;
        let mut dotted = false;
        let mut oct = o;
        for c in rest {
            match c {
                '#' => sharp = 1,
                '.' => dotted = true,
                '0'..='9' => oct = c as i32 - '0' as i32,
                _ => return None,
            }
        }
        if !(1..=64).contains(&len) {
            return None;
        }
        let ms = whole / len as f32 * if dotted { 1.5 } else { 1.0 };
        let hz = if semis < 0 { 0.0 } else { 440.0 * 2f32.powf((semis + sharp - 9) as f32 / 12.0 + (oct - 4) as f32) };
        out.push((hz, ms as u64));
        if out.len() > 300 {
            break;
        }
    }
    (!out.is_empty()).then_some(out)
}
pub static TUNE_PLAYING: AtomicBool = AtomicBool::new(false);
pub fn play_tune(spec: &str) {
    let spec = spec.trim();
    // the Dutch names earlier versions had are still taken
    const OLD: [(&str, &str); 17] = [("klaar", "done"), ("vrolijk", "happy"), ("slaap", "sleep"), ("bergkoning", "mountainking"), ("vaderjacob", "frerejacques"), ("kortjakje", "twinkle"), ("jarig", "birthday"), ("vijfde", "fifth"), ("turks", "turkishmarch"), ("lente", "spring"), ("bruidsmars", "weddingmarch"), ("stillenacht", "silentnight"), ("dennenboom", "tannenbaum"), ("eendjes", "ducklings"), ("taptoe", "taps"), ("lammetje", "marylamb"), ("aanval", "charge")];
    let spec = OLD.iter().find(|(o, _)| *o == spec).map(|(_, n)| *n).unwrap_or(spec);
    let rtttl = TUNES.iter().find(|(n, _)| *n == spec).map(|(_, r)| *r).unwrap_or(spec);
    let Some(notes) = parse_rtttl(rtttl) else {
        eprintln!("tune: not a known name and not RTTTL");
        return;
    };
    // one tune at a time; a second request while one plays is dropped
    if TUNE_PLAYING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let mut total = 0u64;
        for (hz, ms) in notes {
            // at most 30 s of music
            if total + ms > 30_000 {
                break;
            }
            total += ms;
            if hz > 0.0 {
                piezo_tone(hz.clamp(100.0, 8000.0));
                std::thread::sleep(Duration::from_millis(ms.saturating_sub(12)));
                piezo_tone(0.0);
                std::thread::sleep(Duration::from_millis(12.min(ms))); // a small gap between notes
            } else {
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        piezo_tone(0.0);
        TUNE_PLAYING.store(false, Ordering::Relaxed);
    });
}
// Raw ADBS counts for one settings step (6 felt twitchy, 14 still too quick).
pub const ROT_PER_STEP: i32 = 28;
pub const ROT_HYSTERESIS: i32 = 10;
/// Where the ring is between two steps: -1.0..1.0 of a step (+ = towards a higher value), and
/// when it last moved (ms since the start of the program). The dial draws its knob there, so
/// it follows the finger at every count, not only at every step; after a short rest it shows
/// the value again.
pub static RING_FRAC_X1000: AtomicI32 = AtomicI32::new(0);
pub static RING_MOVED_MS: AtomicU64 = AtomicU64::new(0);
pub fn ms_since_start() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}
/// The part of a step the ring is past the value, when it moved in the last `rest_ms`; else 0.
pub fn ring_frac(rest_ms: u64) -> f32 {
    if ms_since_start().saturating_sub(RING_MOVED_MS.load(Ordering::Relaxed)) > rest_ms {
        return 0.0;
    }
    RING_FRAC_X1000.load(Ordering::Relaxed) as f32 / 1000.0
}
// ---- backlight + panel power (lm3530 via /sys/class/backlight) ----
pub fn backlight_path() -> Option<String> {
    for e in std::fs::read_dir("/sys/class/backlight").ok()?.flatten() {
        return Some(e.path().to_string_lossy().into_owned());
    }
    None
}
pub fn backlight_set(bp: &Option<String>, level: u32) {
    if let Some(bp) = bp {
        let _ = std::fs::write(format!("{}/brightness", bp), level.to_string());
    }
}
// FBIOBLANK: 0 = unblank, 4 = FB_BLANK_POWERDOWN (panel off = real power saving).
pub fn fb_blank(f: &File, blank: bool) {
    let arg: libc::c_int = if blank { 4 } else { 0 };
    unsafe { libc::ioctl(f.as_raw_fd(), 0x4611, arg) };
}
/// What is on the panel now, to copy only the lines of a frame that changed: the panel memory
/// is slow to write, and a whole frame is 400 kB.
static SHOWN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
pub fn present(fb: &Fb, f: &mut File, map: &mut Option<*mut u8>, len: usize) {
    let src = unsafe { std::slice::from_raw_parts(fb.buf.as_ptr() as *const u8, len) };
    match map {
        Some(p) => {
            let mut shown = SHOWN.lock().unwrap();
            if shown.len() != fb.buf.len() {
                shown.clear();
                shown.extend_from_slice(&fb.buf);
                unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), *p, len) };
                return;
            }
            for (y, (new, old)) in fb.buf.chunks(W).zip(shown.chunks_mut(W)).enumerate() {
                if new != old {
                    old.copy_from_slice(new);
                    unsafe { std::ptr::copy_nonoverlapping(new.as_ptr() as *const u8, p.add(y * W * 4), W * 4) };
                }
            }
        }
        None => { let _ = fb.write_to(f); }
    }
}
// ======================================================================================
// The generic thermostat screen: a dial like the thermostat card of Home Assistant.
// ======================================================================================
pub const RING_REV_DEFAULT: i32 = 1300;
pub static RING_REV: AtomicI32 = AtomicI32::new(RING_REV_DEFAULT); // kept in the settings file for the web page
pub static ROW: AtomicU32 = AtomicU32::new(0); // cursor in the menu and on the settings page
pub static EDIT: AtomicBool = AtomicBool::new(false); // a value is selected: the ring changes it


// pages
pub const P_DIAL: usize = 0;
pub const P_MENU: usize = 1;
pub const P_STATUS: usize = 2;
pub const P_INSTALL: usize = 3;
pub const P_SETTINGS: usize = 4;
pub const P_CONFIRM: usize = 5;
pub const P_SPLASH: usize = 6;
pub const P_WIFI: usize = 7; // the WiFi setup access point is open (j49-wifi): what to do
pub const P_LANG: usize = 8; // no language chosen yet (a first start): choose one
pub const P_UPDATE: usize = 9; // Settings > Updates: the version, look for a new one, install it
pub const SPLASH_MS: u64 = 2500;

/// What the dial shows, gathered in one place. J49_DEMO=1 gives sample values (screenshots on a
/// PC); J49_DEMO=live gives a simulated room that follows the ring (the desktop emulator).
pub struct View {
    pub room: Option<(f32, f32)>,
    pub heat_mode: bool,
    /// MODE_OFF .. MODE_AUTO; the cool target; cooling runs now
    pub mode: u32,
    pub cool_to: f32,
    pub cooling: bool,
    pub away: bool,
    pub setpoint: f32,
    pub away_temp: f32,
    pub demand: bool,
    pub relay: bool,
    pub wait: u64,
    pub frost: bool,
    pub backplate: bool,
    pub next: Option<(u64, u64)>, // hhmm, tenths
}
pub fn view() -> View {
    let demo = std::env::var("J49_DEMO").ok();
    if demo.as_deref() == Some("live") {
        // for the desktop emulator: a room of 19.4 degrees and a heating that follows the target
        let (heat_mode, away) = (HEAT_MODE.load(Ordering::Relaxed), AWAY.load(Ordering::Relaxed));
        let (setpoint, away_temp) = (SETPOINT_X10.load(Ordering::Relaxed) as f32 / 10.0, AWAY_X10.load(Ordering::Relaxed) as f32 / 10.0);
        let demand = heat_mode && (if away { away_temp } else { setpoint }) > 19.4;
        return View { room: Some((19.4, 44.0)), heat_mode, mode: HVAC_MODE.load(Ordering::Relaxed), cool_to: COOL_X10.load(Ordering::Relaxed) as f32 / 10.0, cooling: false, away, setpoint, away_temp, demand, relay: demand, wait: 0, frost: false, backplate: true, next: None };
    }
    if demo.is_some() {
        return View {
            room: Some((19.4, 44.0)),
            heat_mode: true,
            mode: MODE_HEAT,
            cool_to: 24.0,
            cooling: false,
            away: false,
            setpoint: 20.5,
            away_temp: 15.0,
            demand: true,
            relay: true,
            wait: 0,
            frost: false,
            backplate: true,
            next: Some((2230, 160)),
        };
    }
    let heat = bpd_file("heat", 30);
    let g = |k: &str| heat.as_ref().and_then(|m| m.get(k).copied());
    View {
        room: room_temp(),
        heat_mode: HEAT_MODE.load(Ordering::Relaxed),
        mode: HVAC_MODE.load(Ordering::Relaxed),
        cool_to: COOL_X10.load(Ordering::Relaxed) as f32 / 10.0,
        cooling: g("cool") == Some(1),
        away: AWAY.load(Ordering::Relaxed),
        setpoint: SETPOINT_X10.load(Ordering::Relaxed) as f32 / 10.0,
        away_temp: AWAY_X10.load(Ordering::Relaxed) as f32 / 10.0,
        demand: g("demand") == Some(1),
        relay: g("relay") == Some(1),
        wait: g("wait").unwrap_or(0),
        frost: g("frost") == Some(1),
        backplate: heat.is_some(),
        next: if SCHEDULE_ON.load(Ordering::Relaxed) && g("sched") == Some(1) { Some((g("next_hhmm").unwrap_or(0), g("next_x10").unwrap_or(0))) } else { None },
    }
}

/// Part of a ring between two angles (degrees, clockwise from straight down-left; see dial_angle).
pub fn arc(fb: &mut Fb, a0: f32, a1: f32, r_in: f32, r_out: f32, c: u32) {
    let (lo, hi) = (r_in * r_in, r_out * r_out);
    for y in (CY - r_out) as i32..=(CY + r_out) as i32 {
        for x in (CX - r_out) as i32..=(CX + r_out) as i32 {
            let (dx, dy) = (x as f32 + 0.5 - CX, y as f32 + 0.5 - CY);
            let d2 = dx * dx + dy * dy;
            if d2 < lo || d2 > hi {
                continue;
            }
            // 0 degrees = straight down, growing clockwise
            let mut a = (-dx).atan2(dy).to_degrees();
            if a < 0.0 {
                a += 360.0;
            }
            if a >= a0 && a <= a1 {
                fb.put(x, y, c);
            }
        }
    }
}
// The dial runs from 45 degrees (bottom left) clockwise over the top to 315 degrees (bottom
// right), 270 degrees for 9..32 degrees C; the gap at the bottom holds the clock.
pub const DIAL_A0: f32 = 45.0;
pub const DIAL_A1: f32 = 315.0;
pub fn dial_angle(temp: f32) -> f32 {
    let f = ((temp - SETPOINT_MIN_X10 as f32 / 10.0) / ((SETPOINT_MAX_X10 - SETPOINT_MIN_X10) as f32 / 10.0)).clamp(0.0, 1.0);
    DIAL_A0 + f * (DIAL_A1 - DIAL_A0)
}
pub fn dial_point(angle: f32, r: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (CX - r * a.sin(), CY + r * a.cos())
}
pub fn wifi_icon(fb: &mut Fb, x: i32, y: i32) {
    let link = WIFI_LINK.load(Ordering::Relaxed);
    let bars = if link == 2 { WIFI_BARS.load(Ordering::Relaxed) } else { 0 };
    for k in 0..3 {
        let h = 4 + k * 3;
        let c = if link == 0 { c::error() } else if k < bars { c::text() } else { c::line() };
        fb.rect(x + k * 5, y + 10 - h, 3, h, c);
    }
}
pub fn flame_icon(fb: &mut Fb, cx: i32, cy: i32, c: u32) {
    // a small flame: a drop with a notch
    for (dy, half) in [(-7, 0), (-6, 1), (-5, 1), (-4, 2), (-3, 2), (-2, 3), (-1, 4), (0, 4), (1, 4), (2, 4), (3, 3), (4, 2)] {
        fb.rect(cx - half, cy + dy, half * 2 + 1, 1, c);
    }
    for (dy, half) in [(0, 0), (1, 1), (2, 1), (3, 1)] {
        fb.rect(cx - half, cy + dy, half * 2 + 1, 1, c::bg());
    }
}
/// Everything the dial shows, worked out from the state: the default screen and a skin both use it.
pub struct DialData {
    pub target: f32,
    pub heat_mode: bool,
    pub heating: bool,
    /// the colour of the dial up to the target (accent, heat or dim)
    pub col: u32,
    /// the room: (temperature, humidity)
    pub room: Option<(f32, f32)>,
    pub state: String,
    pub state_col: u32,
    pub flame: bool,
    /// the target was moved a moment ago
    pub touched: bool,
    pub whole: String,
    pub rest: String,
    pub room_text: String,
    pub now_text: String,
    pub next_text: Option<String>,
    pub clock: Option<String>,
    /// WiFi: 0 no link, 2 connected; bars 0..3
    pub wifi_link: i32,
    pub wifi_bars: i32,
    /// mode auto (and not away): two targets, heat_to below and cool_to above (docs/hvac.md)
    pub auto: bool,
    /// mode cool (not away): the target is the cool target; cooling runs now
    pub cool_mode: bool,
    pub cooling: bool,
    pub heat_to: f32,
    pub cool_to: f32,
    pub heat_text: String,
    pub cool_text: String,
    /// the next step of the schedule alone (next_text also holds COOL TO in mode auto, for a
    /// screen that shows only one target)
    pub sched_text: Option<String>,
    /// the battery modes of j49-sleep: 0 normal, 1 saving, 2 long sleep
    pub battery_mode: u8,
}
pub fn dial_data() -> DialData {
    let v = view();
    // the number on the dial: the cool target in mode cool, else the heat target (auto: the
    // lower one; the upper one is on the line below)
    let target = if v.away { v.away_temp.min(v.setpoint) } else if v.mode == MODE_COOL { v.cool_to } else { v.setpoint };
    let heating = v.demand && v.relay && !v.cooling;
    let cooling = v.cooling;
    let col = if !v.heat_mode {
        c::dim()
    } else if heating {
        c::heat()
    } else if cooling || v.mode == MODE_COOL {
        c::info()
    } else {
        c::accent()
    };
    // what the heating does
    let wait = format!("{} {}:{:02}", t("screen.wait"), v.wait / 60, v.wait % 60);
    let (state, state_col): (String, u32) = if !v.backplate {
        (t("screen.no_backplate").into(), c::error())
    } else if v.frost {
        (t("screen.frost_protection").into(), c::heat())
    } else if !v.heat_mode {
        (t("screen.off").into(), c::dim())
    } else if v.room.is_none() {
        (t("screen.no_temperature").into(), c::error())
    } else if heating {
        (t("screen.heating").into(), c::heat())
    } else if cooling {
        (t("screen.cooling").into(), c::info())
    } else if v.demand {
        (t("screen.calling_for_heat").into(), c::accent())
    } else if v.wait > 0 {
        (wait, c::accent())
    } else if v.away {
        (t("screen.away").into(), c::info())
    } else {
        (t("screen.idle").into(), c::ok())
    };
    let (whole, rest) = temp_parts(target);
    let (room_text, now_text) = match v.room {
        Some((temp, rh)) => (fmt_temp(temp), format!("{} {:.0}%", t("screen.now"), rh)),
        None => ("--".into(), String::new()),
    };
    let link = WIFI_LINK.load(Ordering::Relaxed) as i32;
    let sched_text = v.next.map(|(hm, x)| format!("{}  {}", fmt_clock((hm / 100) as i32, (hm % 100) as i32), fmt_temp(x as f32 / 10.0)));
    let sl = std::fs::read_to_string("/run/j49-sleep.state").unwrap_or_default();
    let flag = |k: &str| sl.lines().any(|l| l == format!("{k}=1"));
    DialData {
        battery_mode: if flag("long") { 2 } else if flag("saving") { 1 } else { 0 },
        auto: v.mode == MODE_AUTO && !v.away && v.heat_mode,
        cool_mode: v.mode == MODE_COOL && !v.away && v.heat_mode,
        cooling,
        heat_to: v.setpoint,
        cool_to: v.cool_to,
        heat_text: fmt_temp(v.setpoint),
        cool_text: fmt_temp(v.cool_to),
        sched_text: sched_text.clone(),
        target,
        heat_mode: v.heat_mode,
        heating,
        col,
        room: v.room,
        state,
        state_col,
        flame: heating || v.frost,
        touched: unix_now() <= SP_TOUCHED.load(Ordering::Relaxed) + 3,
        whole,
        rest,
        room_text,
        now_text,
        next_text: sched_text.or_else(|| {
            // mode auto: the cool target, under the heat target
            (v.mode == MODE_AUTO && !v.away).then(|| format!("{} {}", t("screen.cool_to"), fmt_temp(v.cool_to)))
        }),
        clock: local_now().map(|(_, _, _, h, m)| fmt_clock(h, m)),
        wifi_link: link,
        wifi_bars: if link == 2 { WIFI_BARS.load(Ordering::Relaxed) as i32 } else { 0 },
    }
}

/// One row of a list: a label, a value, a highlight when the cursor is on it.
pub fn list_row(fb: &mut Fb, y: i32, label: &str, value: &str, vcol: u32, selected: bool, editing: bool) {
    let (x, w, h) = (46, 228, 26);
    fb.rect(x, y, w, h, if selected { c::surface2() } else { c::surface() });
    if selected {
        let c = if editing { c::heat() } else { c::accent() };
        fb.rect(x, y, 3, h, c);
    }
    fb.text(x + 12, y + 9, label, 1, if selected { c::strong() } else { c::text() });
    fb.text(x + w - 10 - Fb::text_w(value, 1), y + 9, value, 1, vcol);
}
pub fn on_off(on: bool) -> (&'static str, u32) {
    if on {
        (t("screen.on"), c::ok())
    } else {
        (t("screen.off"), c::dim())
    }
}
/// One row of a list page.
pub struct UiRow {
    pub label: String,
    pub value: String,
    pub color: u32,
    pub selected: bool,
    pub editing: bool,
    /// the value is wait_dots(): drawn in a fixed place, so the row does not move
    pub wait: bool,
}
/// A page that is a list: the menu, the settings, the status.
pub struct ListPage {
    pub title: &'static str,
    pub rows: Vec<UiRow>,
    pub hint: &'static str,
    /// the list goes on above / below the rows that are shown
    pub above: bool,
    pub below: bool,
}
fn ui_rows(rows: &[(&str, &str, u32)], row: u32, edit: bool) -> Vec<UiRow> {
    rows.iter()
        .enumerate()
        .map(|(i, (l, v, col))| UiRow { label: l.to_string(), value: v.to_string(), color: *col, selected: i as u32 == row, editing: edit && i as u32 == row, wait: false })
        .collect()
}
/// The languages there are: (code, its own name).
pub fn languages() -> Vec<(String, String)> {
    list_files("lang", "txt", &BUILTIN_LANGS)
        .into_iter()
        .map(|code| {
            let name = find_file("lang", &code, "txt", &BUILTIN_LANGS)
                .and_then(|t| t.lines().find_map(|l| l.strip_prefix("lang.name=").map(|n| n.trim().to_string())))
                .unwrap_or_else(|| code.to_uppercase());
            (code, name)
        })
        .collect()
}
/// The question of a first start: which language. The texts follow the row under the cursor.
pub fn language_page() -> ListPage {
    let row = ROW.load(Ordering::Relaxed);
    let langs = languages();
    let rows: Vec<(&str, &str, u32)> = langs.iter().map(|(_, name)| (name.as_str(), "", c::text())).collect();
    ListPage { title: t("screen.language"), rows: ui_rows(&rows, row, false), hint: t("screen.turn_move_click_choose"), above: false, below: false }
}
/// The modes the equipment allows (bpd, from the wires of the backplate and cooling over MQTT).
pub fn load_hvac_modes() {
    // (no age: bpd writes this file when it starts and when the equipment changes, it has no t=)
    if let Some(m) = bpd_file("hvac", u64::MAX).and_then(|h| h.get("modes").copied()) {
        HVAC_MODES.store((m as u32 & 0b1111) | 1, Ordering::Relaxed);
    }
}
/// The rows of the menu. "Cool to" is there only while cooling is offered (a backplate that
/// cools, or cooling over MQTT): the ring moves both targets of mode auto, this row one alone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuItem {
    Mode,
    CoolTo,
    Schedule,
    Away,
    Status,
    Settings,
    Back,
}
pub fn menu_items() -> Vec<MenuItem> {
    let mut v = vec![MenuItem::Mode];
    if HVAC_MODES.load(Ordering::Relaxed) & 0b0100 != 0 {
        v.push(MenuItem::CoolTo);
    }
    v.extend([MenuItem::Schedule, MenuItem::Away, MenuItem::Status, MenuItem::Settings, MenuItem::Back]);
    v
}
pub fn menu_row_of(item: MenuItem) -> u32 {
    menu_items().iter().position(|i| *i == item).unwrap_or(0) as u32
}
pub fn menu_page() -> ListPage {
    let (row, edit) = (ROW.load(Ordering::Relaxed), EDIT.load(Ordering::Relaxed));
    let mode = HVAC_MODE.load(Ordering::Relaxed);
    let (s, sc) = on_off(SCHEDULE_ON.load(Ordering::Relaxed));
    let (a, ac) = on_off(AWAY.load(Ordering::Relaxed));
    let cool = fmt_temp(COOL_X10.load(Ordering::Relaxed) as f32 / 10.0);
    let rows: Vec<(&str, &str, u32)> = menu_items()
        .into_iter()
        .map(|it| match it {
            MenuItem::Mode => (
                t("screen.mode"),
                [t("screen.off"), t("screen.heat"), t("screen.cool"), t("screen.auto")][mode as usize % 4],
                [c::dim(), c::heat(), c::info(), c::accent()][mode as usize % 4],
            ),
            MenuItem::CoolTo => (t("screen.cool_to"), cool.as_str(), c::info()),
            MenuItem::Schedule => (t("screen.schedule"), s, sc),
            MenuItem::Away => (t("screen.away"), a, ac),
            MenuItem::Status => (t("screen.status"), ">", c::dim()),
            MenuItem::Settings => (t("screen.settings"), ">", c::dim()),
            MenuItem::Back => (t("screen.back"), "", c::dim()),
        })
        .collect();
    let hint = if edit { t("screen.click_change_turn_value") } else { t("screen.turn_move_click_choose") };
    ListPage { title: t("screen.menu"), rows: ui_rows(&rows, row, edit), hint, above: false, below: false }
}
// The language is not in this list: it is chosen on the installer page (lang= in
// /var/lib/j49/ui), because the names Home Assistant gets follow it.
// The theme is not here either: it is chosen at the install and changed on the web page of the
// thermostat (an uploaded theme file) or from the theme maker.
pub const SETTINGS_ROWS: u32 = 9;
/// Settings > Diagnostics: extra information for finding faults. On: j49-mqtt publishes the
/// buses as diagnostic sensors, and this program logs every click (page, row, what it did).
/// One setting for the thermostat and its web page: `on` or `off` in DEBUG_FILE.
pub const DEBUG_FILE: &str = "/var/lib/j49/debug";
pub static DEBUG: AtomicBool = AtomicBool::new(false);
pub fn load_debug() {
    DEBUG.store(std::fs::read_to_string(DEBUG_FILE).map(|s| s.trim() == "on").unwrap_or(false), Ordering::Relaxed);
}
pub fn settings_page() -> ListPage {
    let (row, edit) = (ROW.load(Ordering::Relaxed), EDIT.load(Ordering::Relaxed));
    let (w, wc) = on_off(WIFI.load(Ordering::Relaxed));
    let (mut h, mut hc) = on_off(WIFI_SETUP.lock().unwrap().is_some());
    let waiting = HOTSPOT_WANT.lock().unwrap().is_some();
    if waiting {
        (h, hc) = (wait_dots(), c::dim());
    }
    let b = format!("{}%", BRIGHT.load(Ordering::Relaxed) * 100 / 120);
    let vol = format!("{}", VOLUME.load(Ordering::Relaxed));
    let (cv, cvc) = on_off(COOL_VIRTUAL.load(Ordering::Relaxed));
    let (dg, dgc) = on_off(DEBUG.load(Ordering::Relaxed));
    let rows: [(&str, &str, u32); SETTINGS_ROWS as usize] = [
        (t("screen.brightness"), b.as_str(), c::text()),
        (t("screen.volume"), vol.as_str(), c::text()),
        (t("screen.wifi"), w, wc),
        (t("screen.hotspot"), h, hc),
        (t("screen.cool_mqtt"), cv, cvc),
        (t("screen.diagnostics"), dg, dgc),
        (t("screen.updates"), ">", c::dim()),
        (t("screen.restart"), if edit && row == 7 { t("screen.click_yes") } else { "" }, c::error()),
        (t("screen.back"), "", c::dim()),
    ];
    let mut rows = ui_rows(&rows, row, edit);
    rows[3].wait = waiting;
    ListPage { title: t("screen.settings"), rows, hint: t("screen.click_change_turn_value"), above: false, below: false }
}
// ---- Settings > Updates: j49-update does the work, as for the web page ----
pub const UPDATE_ROWS: u32 = 6;
const UPDATE_CONF: &str = "/var/lib/j49/update";
/// prerelease= in the settings of j49-update: test versions are offered too
fn update_pre() -> bool {
    std::fs::read_to_string(UPDATE_CONF).map(|s| s.lines().any(|l| l.trim() == "prerelease=on")).unwrap_or(false)
}
fn set_update_pre(on: bool) {
    let old = std::fs::read_to_string(UPDATE_CONF).unwrap_or_default();
    let mut out: String = old.lines().filter(|l| !l.trim_start().starts_with("prerelease=")).map(|l| format!("{l}\n")).collect();
    out.push_str(&format!("prerelease={}\n", if on { "on" } else { "off" }));
    write_now(UPDATE_CONF, &out);
}
const UPDATE_STATE: &str = "/run/j49-update.state";
const UPDATER: &str = "/usr/bin/j49-update";
/// `j49-update check --now` runs (started from this page)
static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);
/// A version as short as the row allows: v2026.11.30-pre2 -> 11.30-pre2
fn short_version(v: &str) -> String {
    let b = v.as_bytes();
    if b.len() > 6 && b[0] == b'v' && b[1..5].iter().all(|c| c.is_ascii_digit()) && b[5] == b'.' {
        v[6..].to_string()
    } else {
        v.trim_start_matches('v').to_string()
    }
}
fn update_state() -> std::collections::HashMap<String, String> {
    std::fs::read_to_string(UPDATE_STATE)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}
pub fn update_page() -> ListPage {
    let (row, edit) = (ROW.load(Ordering::Relaxed), EDIT.load(Ordering::Relaxed));
    let st = update_state();
    let has = Path::new(UPDATER).exists();
    // what runs: from the last check, else from what j49-update noted at the install, else the commit
    let noted = std::fs::read_to_string("/var/lib/j49/update.installed").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("version=").map(|v| v.trim().to_string())));
    let installed = st.get("installed").cloned().or(noted).filter(|v| !v.is_empty() && !v.starts_with('(')).map(|v| short_version(&v)).unwrap_or_else(|| {
        std::fs::read_to_string("/etc/j49-release").ok().and_then(|r| r.lines().find_map(|l| l.strip_prefix("commit=").map(|c| c.chars().take(8).collect()))).unwrap_or_else(|| "--".into())
    });
    let latest = st.get("latest").cloned().unwrap_or_default();
    let newer = st.get("newer").map(|v| v == "yes").unwrap_or(false);
    let busy = st.contains_key("busy");
    let checking = UPDATE_CHECKING.load(Ordering::Relaxed);
    let error = st.contains_key("error");
    let (latest_v, latest_c): (String, u32) = if !has {
        ("--".into(), c::dim())
    } else if checking {
        (wait_dots().into(), c::dim())
    } else if error && latest.is_empty() {
        (t("screen.update_error").into(), c::error())
    } else if latest.is_empty() {
        ("--".into(), c::dim())
    } else if newer {
        (short_version(&latest), c::ok())
    } else {
        (t("screen.up_to_date").into(), c::dim())
    };
    // j49-update refused: the battery is below what an update needs (3.70 V)
    let battery_low = st.get("error").map(|e| e.contains("battery is low")).unwrap_or(false);
    let install_v: String = if busy {
        wait_dots().into()
    } else if battery_low {
        t("screen.update_battery").into()
    } else if edit && row == 4 {
        t("screen.click_yes").into()
    } else if newer {
        short_version(&latest)
    } else {
        "--".into()
    };
    let pre = on_off(update_pre());
    let rows: [(&str, &str, u32); UPDATE_ROWS as usize] = [
        (t("screen.version"), installed.as_str(), c::text()),
        (t("screen.latest"), latest_v.as_str(), latest_c),
        (t("screen.test_versions"), pre.0, pre.1),
        (t("screen.check"), if checking { wait_dots() } else { "" }, c::text()),
        (t("screen.install"), install_v.as_str(), if newer && !busy { c::heat() } else { c::dim() }),
        (t("screen.back"), "", c::dim()),
    ];
    let mut rows = ui_rows(&rows, row, edit);
    rows[1].wait = checking;
    rows[3].wait = checking;
    rows[4].wait = busy;
    ListPage { title: t("screen.updates"), rows, hint: t("screen.turn_move_click_choose"), above: false, below: false }
}
/// A click on the Updates page.
fn update_click(page: &AtomicUsize, row: u32) {
    let st = update_state();
    let has = Path::new(UPDATER).exists();
    match row {
        2 => {
            // test versions on or off, and look again with the new choice
            set_update_pre(!update_pre());
            update_click(page, 3);
        }
        3 => {
            if !has || UPDATE_CHECKING.swap(true, Ordering::Relaxed) {
                piezo_beep(500.0, 60);
                return;
            }
            std::thread::spawn(|| {
                let _ = std::process::Command::new(UPDATER).args(["check", "--now"]).output();
                UPDATE_CHECKING.store(false, Ordering::Relaxed);
                wake_frame();
            });
        }
        4 => {
            let newer = st.get("newer").map(|v| v == "yes").unwrap_or(false);
            let latest = st.get("latest").cloned().unwrap_or_default();
            if !has || !newer || latest.is_empty() || st.contains_key("busy") {
                piezo_beep(500.0, 60);
            } else if EDIT.swap(false, Ordering::Relaxed) {
                // on its own, as the web page does: the install ends in a restart
                let mut args = vec!["/usr/bin/j49-update".to_string(), "install".into(), latest];
                if let Some(from) = st.get("latest_from").filter(|f| f.starts_with("https://")) {
                    args.push(format!("--from={from}"));
                }
                let _ = std::process::Command::new("setsid").args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            } else {
                EDIT.store(true, Ordering::Relaxed); // ask first: the next click installs, a turn cancels
            }
        }
        5 => {
            EDIT.store(false, Ordering::Relaxed);
            ROW.store(6, Ordering::Relaxed); // the cursor back on "Updates" in the settings
            page.store(P_SETTINGS, Ordering::Relaxed);
        }
        _ => {}
    }
}
/// (free, total) bytes of the file system of `path`.
pub fn fs_space(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some((st.f_bavail as u64 * st.f_frsize as u64, st.f_blocks as u64 * st.f_frsize as u64))
}
fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0).replace('.', t("locale.decimal"))
}
/// Every row of the status page: (label, value, colour of the value).
pub fn status_rows() -> Vec<(&'static str, String, u32)> {
    let ip = iface_ip("wlan0");
    let room = room_temp();
    // movement: any (a weak PIR level), near (a strong one); see bpd NEAR_LEVEL
    let pir = bpd_file("pir", 30);
    let recent = |k: &str| pir.as_ref().and_then(|m| m.get(k).copied()).map(|t| unix_now() <= t + 30);
    let (any, near) = (recent("motion_t"), recent("near_t"));
    let yes_no = |b: Option<bool>| match b { Some(true) => t("screen.yes").to_string(), Some(false) => t("screen.no").to_string(), None => "--".to_string() };
    let light = bpd_file("als", 30).and_then(|m| m.get("vis").copied());
    let batt = batt_mv().map(|mv| format!("{}.{:02} V", mv / 1000, (mv % 1000) / 10)).unwrap_or_else(|| "--".into());
    let kv = |f: &str, k: &str| std::fs::read_to_string(f).ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.strip_prefix('=')).map(|v| v.trim().to_string())));
    let mqtt = kv("/run/j49-mqtt.status", "state");
    // the signal only while the link is up (a value the driver keeps after the link is gone is
    // no signal)
    let dbm = wifi_dbm().filter(|_| wlan_up() && router_ok());
    let v = view();
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mem = meminfo.lines().find_map(|l| l.strip_prefix("MemAvailable:")).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok());
    // the system that runs is what is mounted on "/": the first program the kernel starts
    // (nandio) chooses it, the kernel command line is only its default
    let slot = std::fs::read_to_string("/proc/mounts")
        .ok()
        .and_then(|m| m.lines().filter(|l| l.split_whitespace().nth(1) == Some("/")).last().and_then(|l| l.split_whitespace().next()?.strip_prefix("/dev/mtdblock").map(String::from)))
        .map(|n| match n.as_str() {
            "6" => "ROOT0".to_string(),
            "8" => "ROOT1".to_string(),
            other => format!("MTD{other}"),
        });
    let release = std::fs::read_to_string("/etc/j49-release").unwrap_or_default();
    let commit = release.lines().find_map(|l| l.strip_prefix("commit=")).map(|c| c.trim().chars().take(8).collect::<String>().to_uppercase());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|k| k.trim().to_string());
    let dash = || "--".to_string();
    vec![
        // green only while the link to the access point is up: an address stays on wlan0 when the
        // access point has dropped the thermostat (seen 5 December 2026), so it is no proof
        (t("screen.wifi"), ip.clone().unwrap_or_else(|| t("screen.not_connected").into()), if ip.is_some() && wlan_up() && router_ok() { c::ok() } else { c::error() }),
        (t("screen.signal"), dbm.map(|d| format!("{d} DBM")).unwrap_or_else(dash), match dbm { Some(d) if d >= -70 => c::ok(), Some(d) if d >= -80 => c::text(), Some(_) => c::error(), None => c::dim() }),
        (t("screen.mqtt"), match &mqtt { Some(s) if s == "connected" => t("screen.connected").to_string(), Some(s) => s.to_uppercase(), None => dash() }, match &mqtt { Some(s) if s == "connected" => c::ok(), Some(_) => c::error(), None => c::dim() }),
        (t("screen.backplate"), if bpd_file("pir", 20).is_some() { "OK".into() } else { t("screen.no_data").into() }, if bpd_file("pir", 20).is_some() { c::ok() } else { c::error() }),
        (t("screen.room"), room.map(|(temp, rh)| format!("{} {}  {:.0}%", fmt_temp(temp), t("locale.unit"), rh)).unwrap_or_else(dash), c::text()),
        (t("screen.heat_link"), if v.relay { t("screen.on").to_string() } else { t("screen.off").to_string() }, if v.relay { c::heat() } else { c::dim() }),
        (t("screen.near"), yes_no(near), if near == Some(true) { c::accent() } else { c::text() }),
        (t("screen.far"), yes_no(any.zip(near).map(|(a, n)| a && !n)), c::text()),
        (t("screen.light"), light.map(|v| v.to_string()).unwrap_or_else(dash), c::text()),
        (t("screen.battery"), batt, c::text()),
        (t("screen.uptime"), uptime_str().trim_start_matches("UP ").to_string(), c::text()),
        (t("screen.memory"), mem.map(|k| mb(k * 1024)).unwrap_or_else(dash), c::text()),
        (t("screen.flash"), fs_space("/").map(|(free, _)| mb(free)).unwrap_or_else(dash), c::text()),
        (t("screen.slot"), slot.unwrap_or_else(dash), c::text()),
        (t("screen.version"), commit.filter(|c| !c.is_empty()).unwrap_or_else(dash), c::text()),
        (t("screen.kernel"), kernel.unwrap_or_else(dash), c::text()),
    ]
}
pub fn status_page() -> ListPage {
    let all = status_rows();
    let n = all.len();
    let cur = (ROW.load(Ordering::Relaxed) as usize).min(n.saturating_sub(1));
    // seven rows at a time, the cursor in the middle where the list allows it
    const SHOW: usize = 7;
    let top = cur.saturating_sub(SHOW / 2).min(n.saturating_sub(SHOW));
    let end = (top + SHOW).min(n);
    let rows = all[top..end]
        .iter()
        .enumerate()
        .map(|(i, (l, v, col))| UiRow { label: l.to_string(), value: v.clone(), color: *col, selected: top + i == cur, editing: false, wait: false })
        .collect();
    ListPage { title: t("screen.status"), rows, hint: t("screen.turn_scroll_click_back"), above: top > 0, below: end < n }
}
// ---- WiFi setup: j49-wifi opened its access point because there is no network ----
/// (name of the access point, address of the page) while it is open.
pub static WIFI_SETUP: Mutex<Option<(String, String)>> = Mutex::new(None);
/// The setup page was put away with a click; it comes back when the access point opens again.
pub static WIFI_SETUP_SEEN: AtomicBool = AtomicBool::new(false);
/// The hotspot was asked for in the menu and j49-wifi has not done it yet: (open it?, since).
/// j49-wifi looks every 5 s; until then the row waits and does not take a new click (45 s at
/// most: with the WiFi switched on first, wpa_supplicant starts again too).
pub static HOTSPOT_WANT: Mutex<Option<(bool, std::time::Instant)>> = Mutex::new(None);
/// What j49-update does now (busy= in /run/j49-update.state), for the dial.
pub static UPDATE_BUSY: AtomicBool = AtomicBool::new(false);
/// Three dots that grow, for something that is going on (the frame loop draws every 250 to
/// 500 ms when nobody turns the ring: that is the speed).
pub fn wait_dots() -> &'static str {
    // plain full stops: the fonts of the themes have no bullet
    [".", "..", "...", ""][(ms_since_start() / 500 % 4) as usize]
}
/// The line on the dial while something is going on, or None (without the dots: wait_dots()).
pub fn busy_text() -> Option<String> {
    let what = match *HOTSPOT_WANT.lock().unwrap() {
        Some((true, _)) => t("screen.hotspot.opening"),
        Some((false, _)) => t("screen.hotspot.closing"),
        None if UPDATE_BUSY.load(Ordering::Relaxed) => t("screen.updating"),
        None => return None,
    };
    Some(what.to_string())
}
pub fn spawn_wifi_setup() {
    std::thread::spawn(|| loop {
        // quicker while the menu waits for the hotspot
        let waiting = HOTSPOT_WANT.lock().unwrap().is_some();
        std::thread::sleep(Duration::from_millis(if waiting { 500 } else { 2000 }));
        let busy = std::fs::read_to_string("/run/j49-update.state").map(|s| s.lines().any(|l| l.starts_with("busy="))).unwrap_or(false);
        UPDATE_BUSY.store(busy, Ordering::Relaxed);
        let s = std::fs::read_to_string("/run/j49-wifi.state").unwrap_or_default();
        let get = |k: &str| s.lines().find_map(|l| l.strip_prefix(k).and_then(|v| v.strip_prefix('='))).unwrap_or("").trim().to_string();
        let now = if get("mode") == "ap" { Some((get("ssid").chars().take(20).collect::<String>(), get("ip").chars().take(15).collect::<String>())) } else { None };
        let mut g = WIFI_SETUP.lock().unwrap();
        if *g != now {
            if now.is_some() {
                // light the panel once and show the page again
                WIFI_SETUP_SEEN.store(false, Ordering::Relaxed);
                WAKE.fetch_add(1, Ordering::Relaxed);
                wake_frame();
            }
            *g = now;
        }
        let open = g.is_some();
        drop(g);
        let mut w = HOTSPOT_WANT.lock().unwrap();
        // done, or j49-wifi did not do it (WiFi off, no access point support): stop waiting
        if w.map(|(want, since)| want == open || since.elapsed() > Duration::from_secs(45)).unwrap_or(false) {
            *w = None;
            wake_frame();
        }
    });
}
/// The open web login question: the code, where it came from, the chosen answer, the time left (0..100).
pub struct ConfirmData {
    pub code: String,
    pub ip: String,
    pub yes: bool,
    pub left_pct: i32,
}
pub fn confirm_data() -> Option<ConfirmData> {
    let (code, ip, at) = CONFIRM.lock().unwrap().clone()?;
    let left = (at + WEB_LOGIN_SECS).saturating_sub(unix_now()) as i32;
    Some(ConfirmData { code, ip, yes: CONFIRM_YES.load(Ordering::Relaxed), left_pct: (left * 100 / WEB_LOGIN_SECS as i32).clamp(0, 100) })
}
/// The installer's screen (--screen install): phase, progress and the last message.
pub fn render_install(st: &InstallState) -> Fb {
    let mut fb = Fb::new();
    fb.fill(c::bg());
    fb.text_center(160, 56, "J49", 3, c::accent());
    fb.text_center(160, 96, if st.phase.is_empty() { t("screen.install") } else { st.phase.as_str() }, 2, c::strong());
    arc(&mut fb, DIAL_A0, DIAL_A1, 140.0, 152.0, c::surface2());
    arc(&mut fb, DIAL_A0, DIAL_A0 + (DIAL_A1 - DIAL_A0) * st.pct / 100.0, 140.0, 152.0, if st.code.is_empty() { c::ok() } else { c::error() });
    fb.text_center(160, 136, &format!("{:.0}%", st.pct), 5, c::text());
    fb.text_center(160, 192, &st.target, 1, c::dim());
    fb.text_center(160, 208, &st.info, 1, c::text());
    if !st.code.is_empty() {
        fb.text_center(160, 232, &format!("{} {}", t("screen.error"), st.code), 2, c::error());
    }
    fb
}

// ---- settings file: brightness, volume, wifi, ring counts (kept for the web page) ----
pub fn load_settings() {
    if let Ok(s) = std::fs::read_to_string(format!("{}/settings", SETTINGS_DIR)) {
        for l in s.lines() {
            if let Some((k, v)) = l.split_once('=') {
                if let Ok(n) = v.trim().parse::<u32>() {
                    match k.trim() {
                        "wifi" => WIFI.store(n != 0, Ordering::Relaxed),
                        "ringrev" => RING_REV.store((n as i32).clamp(200, 100_000), Ordering::Relaxed),
                        "brightness" => BRIGHT.store(n.clamp(10, 120), Ordering::Relaxed),
                        "volume" => VOLUME.store(n.min(10), Ordering::Relaxed),
                        _ => {}
                    }
                }
            }
        }
    }
}
pub fn save_settings() {
    write_later(
        &format!("{}/settings", SETTINGS_DIR),
        format!(
            "brightness={}\nvolume={}\nwifi={}\nringrev={}\n",
            BRIGHT.load(Ordering::Relaxed),
            VOLUME.load(Ordering::Relaxed),
            WIFI.load(Ordering::Relaxed) as u32,
            RING_REV.load(Ordering::Relaxed)
        ),
    );
}
/// External power: VBUS from the TWL4030 (USB) or frames from the backplate in the last 5 s.
pub fn external_power() -> bool {
    let vbus = read_trim("/sys/devices/platform/68000000.ocp/48070000.i2c/i2c-0/0-0048/48070000.i2c:twl@48:twl4030-usb/vbus")
        .map(|s| s == "on")
        .unwrap_or(false);
    vbus || bpd_file("pir", 5).is_some()
}

// Once a second: settings other programs changed, WiFi for the icon, and our own state for them.
pub fn spawn_housekeeping() {
    std::thread::spawn(|| {
        let stamp = || std::fs::metadata(format!("{}/settings", SETTINGS_DIR)).and_then(|m| m.modified()).ok();
        let mut seen = stamp();
        let ui_stamp = || std::fs::metadata(UI_FILE).and_then(|m| m.modified()).ok();
        let mut ui_seen = ui_stamp();
        let mut last_asleep = None;
        // what this screen can do, for j49-mqtt: tunes yes, speech no
        let _ = std::fs::write("/run/j49-screen.caps", format!("{}\n", skin().caps()));
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if unix_now() > SP_TOUCHED.load(Ordering::Relaxed) + 2 {
                load_thermostat();
            }
            load_hvac_modes();
            load_debug();
            let link = if !WIFI.load(Ordering::Relaxed) {
                0
            } else if wlan_up() && iface_ip("wlan0").is_some() && router_ok() {
                2
            } else {
                1
            };
            WIFI_LINK.store(link, Ordering::Relaxed);
            WIFI_BARS.store(match wifi_dbm() { Some(d) if d >= -62 => 3, Some(d) if d >= -74 => 2, _ => 1 }, Ordering::Relaxed);
            let asleep = ASLEEP.load(Ordering::Relaxed);
            if last_asleep != Some(asleep) {
                last_asleep = Some(asleep);
                let _ = std::fs::write("/run/j49-screen.state.tmp", format!("asleep={}\n", asleep as u8));
                let _ = std::fs::rename("/run/j49-screen.state.tmp", "/run/j49-screen.state");
            }
            // the web page changed the language or the theme
            if ui_stamp() != ui_seen {
                ui_seen = ui_stamp();
                load_ui();
            }
            let now = stamp();
            if now != seen {
                seen = now;
                load_settings();
                if !asleep {
                    backlight_set(&backlight_path(), BRIGHT.load(Ordering::Relaxed));
                }
            }
            let _ = std::fs::write("/run/j49-screen.ring", format!("{}\n", RING_TOTAL.load(Ordering::Relaxed)));
        }
    });
}

// Control FIFO: wake, sleep, page N (0 dial, 1 menu, 2 status, 4 settings), tune <name or RTTTL>.
pub fn spawn_control() {
    std::thread::spawn(|| {
        let path = std::ffi::CString::new(CTRL_FIFO).unwrap();
        unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
        loop {
            if let Ok(f) = File::open(CTRL_FIFO) {
                for line in std::io::BufRead::lines(std::io::BufReader::new(f)).flatten() {
                    if skin().command(&line) {
                    } else if let Some(t) = line.strip_prefix("tune ") {
                        play_tune(t);
                    } else if line.trim() == "wake" {
                        WAKE.fetch_add(1, Ordering::Relaxed);
                wake_frame();
                    } else if line.trim() == "sleep" {
                        SLEEP_NOW.store(true, Ordering::Relaxed);
                    } else if let Some(n) = line.strip_prefix("page ") {
                        if let Ok(n) = n.trim().parse::<u32>() {
                            if n <= 2 || n == 4 || n as usize >= P_SKIN {
                                PAGE_REQ.store(n, Ordering::Relaxed);
                                WAKE.fetch_add(1, Ordering::Relaxed);
                wake_frame();
                            }
                        }
                    }
                }
            } else {
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    });
}

/// A click of the ring. With Settings > Diagnostics on, it is logged with what it did.
pub fn click(page: &AtomicUsize) {
    if !DEBUG.load(Ordering::Relaxed) {
        return click_do(page);
    }
    let st = |page: &AtomicUsize| format!("page {} row {} edit {} mode {}", page.load(Ordering::Relaxed), ROW.load(Ordering::Relaxed), EDIT.load(Ordering::Relaxed) as u8, HVAC_MODE.load(Ordering::Relaxed));
    let before = st(page);
    click_do(page);
    eprintln!("click: {before} -> {}", st(page));
}
fn click_do(page: &AtomicUsize) {
    if skin().click(page) {
        return;
    }
    let p = page.load(Ordering::Relaxed);
    let row = ROW.load(Ordering::Relaxed);
    match p {
        P_LANG => {
            if let Some((code, _)) = languages().get(row as usize) {
                set_language(code);
            }
            LANG_KNOWN.store(true, Ordering::Relaxed);
            save_ui();
            ROW.store(0, Ordering::Relaxed);
            page.store(P_DIAL, Ordering::Relaxed);
        }
        P_DIAL => {
            ROW.store(0, Ordering::Relaxed);
            EDIT.store(false, Ordering::Relaxed);
            page.store(P_MENU, Ordering::Relaxed);
        }
        P_MENU => match menu_items().get(row as usize).copied().unwrap_or(MenuItem::Back) {
            MenuItem::CoolTo => {
                // a click starts the change, the next one ends it (and saves)
                let edit = !EDIT.fetch_xor(true, Ordering::Relaxed);
                if !edit {
                    save_thermostat();
                }
            }
            MenuItem::Mode => {
                // the next mode the equipment allows: off, heat, cool, auto
                set_mode(next_mode());
                save_thermostat();
            }
            MenuItem::Schedule => {
                let on = !SCHEDULE_ON.fetch_xor(true, Ordering::Relaxed);
                if on && !Path::new(SCHEDULE_FILE).exists() {
                    let _ = std::fs::create_dir_all("/var/lib/j49");
                    let _ = std::fs::write(SCHEDULE_FILE, SCHEDULE_DEFAULT);
                }
                let _ = std::fs::remove_file("/var/lib/j49/schedule.state"); // bpd applies the change in force now
                save_thermostat();
            }
            MenuItem::Away => {
                AWAY.fetch_xor(true, Ordering::Relaxed);
                save_thermostat();
            }
            MenuItem::Status => {
                ROW.store(0, Ordering::Relaxed);
                page.store(P_STATUS, Ordering::Relaxed)
            }
            MenuItem::Settings => {
                ROW.store(0, Ordering::Relaxed);
                page.store(P_SETTINGS, Ordering::Relaxed);
            }
            MenuItem::Back => page.store(P_DIAL, Ordering::Relaxed),
        },
        P_STATUS => {
            ROW.store(menu_row_of(MenuItem::Status), Ordering::Relaxed); // the cursor back on "Status" in the menu
            page.store(P_MENU, Ordering::Relaxed)
        }
        P_SETTINGS => {
            let edit = EDIT.load(Ordering::Relaxed);
            match row {
                0 | 1 => {
                    EDIT.store(!edit, Ordering::Relaxed);
                }
                2 => {
                    let on = !WIFI.fetch_xor(true, Ordering::Relaxed);
                    save_settings();
                    std::thread::spawn(move || wifi_apply(on));
                }
                3 => {
                    // the setup hotspot (j49-wifi does the work): open it now, or close it
                    if HOTSPOT_WANT.lock().unwrap().is_some() {
                        piezo_beep(500.0, 60); // still busy with the last click
                    } else {
                        let open = WIFI_SETUP.lock().unwrap().is_some();
                        if !open && !WIFI.swap(true, Ordering::Relaxed) {
                            // the hotspot needs the WiFi: switch it on first. j49-wifi reads
                            // wifi= in the settings file, so that is written now, not later.
                            save_settings();
                            std::thread::spawn(flush_writes);
                            wifi_apply(true);
                        }
                        let _ = std::fs::write("/run/j49-wifi.want", if open { "off\n" } else { "on\n" });
                        *HOTSPOT_WANT.lock().unwrap() = Some((!open, std::time::Instant::now()));
                    }
                }
                4 => {
                    // cooling over MQTT on or off; off leaves cool and auto: back to heat
                    let on = !COOL_VIRTUAL.fetch_xor(true, Ordering::Relaxed);
                    // a backplate that cools by itself (a US one with Y1) does not need this
                    let cools = std::fs::read_to_string("/run/bpd/hvac").map(|t| t.lines().any(|l| l == "equipment=us")).unwrap_or(false);
                    if on {
                        HVAC_MODES.fetch_or(0b1100, Ordering::Relaxed);
                    } else if !cools {
                        HVAC_MODES.fetch_and(!0b1100, Ordering::Relaxed);
                        if matches!(HVAC_MODE.load(Ordering::Relaxed), MODE_COOL | MODE_AUTO) {
                            set_mode(MODE_HEAT);
                        }
                    }
                    save_thermostat();
                }
                5 => {
                    let on = !DEBUG.fetch_xor(true, Ordering::Relaxed);
                    let _ = std::fs::create_dir_all("/var/lib/j49");
                    let _ = std::fs::write(DEBUG_FILE, if on { "on\n" } else { "off\n" });
                }
                6 => {
                    ROW.store(0, Ordering::Relaxed);
                    page.store(P_UPDATE, Ordering::Relaxed);
                }
                7 => {
                    if edit {
                        save_settings();
                        flush_writes();
                        let _ = std::process::Command::new("systemctl").arg("reboot").spawn();
                    } else {
                        EDIT.store(true, Ordering::Relaxed); // ask first: the next click restarts, a turn cancels
                    }
                }
                _ => {
                    ROW.store(menu_row_of(MenuItem::Settings), Ordering::Relaxed); // the cursor back on "Settings" in the menu
                    page.store(P_MENU, Ordering::Relaxed);
                }
            }
        }
        P_UPDATE => update_click(page, row),
        P_CONFIRM => {
            web_answer(CONFIRM_YES.load(Ordering::Relaxed));
            page.store(P_DIAL, Ordering::Relaxed);
        }
        P_WIFI => {
            // put the setup page away; the dial is behind it
            WIFI_SETUP_SEEN.store(true, Ordering::Relaxed);
            page.store(P_DIAL, Ordering::Relaxed);
        }
        _ => {}
    }
    piezo_click();
}
/// One step of the ring: +1 clockwise, -1 the other way.
pub fn turn(page: &AtomicUsize, step: i32) {
    if skin().turn(page, step) {
        return;
    }
    let p = page.load(Ordering::Relaxed);
    match p {
        P_LANG => {
            let langs = languages();
            let row = ROW.load(Ordering::Relaxed);
            let new = (row as i32 + step).clamp(0, langs.len() as i32 - 1) as u32;
            if new != row {
                ROW.store(new, Ordering::Relaxed);
                piezo_beep(1300.0, 15);
                // the page speaks the language under the cursor
                set_language(&langs[new as usize].0);
            }
        }
        P_DIAL => {
            if !HEAT_MODE.load(Ordering::Relaxed) {
                return;
            }
            SP_TOUCHED.store(unix_now(), Ordering::Relaxed);
            // somebody turned the ring: home again
            if AWAY.swap(false, Ordering::Relaxed) {
                save_thermostat();
                piezo_beep(2400.0, 40);
                return;
            }
            // the target of the mode: heat, cool, or in auto both together (the band moves)
            let mode = HVAC_MODE.load(Ordering::Relaxed);
            let target = if mode == MODE_COOL { &COOL_X10 } else { &SETPOINT_X10 };
            let old = target.load(Ordering::Relaxed);
            let new = (old + step * 5).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10);
            target.store(new, Ordering::Relaxed);
            if mode == MODE_AUTO {
                let cool = (COOL_X10.load(Ordering::Relaxed) + new - old).max(new + AUTO_GAP_X10).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10);
                COOL_X10.store(cool, Ordering::Relaxed);
            }
            if new != old {
                // handed to the writer thread, written when the ring rests (write_later)
                save_thermostat();
                piezo_beep(900.0 + (new - SETPOINT_MIN_X10) as f32 * 8.0, 20);
            } else {
                piezo_beep(300.0, 60);
            }
        }
        P_MENU => {
            let items = menu_items();
            let old = ROW.load(Ordering::Relaxed) as i32;
            if EDIT.load(Ordering::Relaxed) && items.get(old as usize) == Some(&MenuItem::CoolTo) {
                // the cool target alone, half a degree a step; in mode auto it stays above the
                // heat target
                let mut cool = (COOL_X10.load(Ordering::Relaxed) + step * 5).clamp(SETPOINT_MIN_X10, SETPOINT_MAX_X10);
                if HVAC_MODE.load(Ordering::Relaxed) == MODE_AUTO {
                    cool = cool.max(SETPOINT_X10.load(Ordering::Relaxed) + AUTO_GAP_X10);
                }
                COOL_X10.store(cool, Ordering::Relaxed);
                piezo_beep(900.0 + (cool - SETPOINT_MIN_X10) as f32 * 8.0, 20);
            } else {
                EDIT.store(false, Ordering::Relaxed);
                let new = (old + step).clamp(0, items.len() as i32 - 1);
                ROW.store(new as u32, Ordering::Relaxed);
                if new != old {
                    piezo_beep(1300.0, 15);
                }
            }
        }
        P_STATUS => {
            let old = ROW.load(Ordering::Relaxed) as i32;
            let new = (old + step).clamp(0, status_rows().len() as i32 - 1);
            ROW.store(new as u32, Ordering::Relaxed);
            if new != old {
                piezo_beep(1300.0, 15);
            }
        }
        P_SETTINGS => {
            let row = ROW.load(Ordering::Relaxed);
            if !EDIT.load(Ordering::Relaxed) {
                let new = (row as i32 + step).clamp(0, SETTINGS_ROWS as i32 - 1);
                ROW.store(new as u32, Ordering::Relaxed);
                if new != row as i32 {
                    piezo_beep(1300.0, 15);
                }
            } else if row == 0 {
                let b = (BRIGHT.load(Ordering::Relaxed) as i32 + step * 6).clamp(10, 120) as u32;
                BRIGHT.store(b, Ordering::Relaxed);
                backlight_set(&backlight_path(), b);
                save_settings();
            } else if row == 1 {
                let v = (VOLUME.load(Ordering::Relaxed) as i32 + step).clamp(0, 10) as u32;
                VOLUME.store(v, Ordering::Relaxed);
                save_settings();
                piezo_beep(800.0 + v as f32 * 240.0, 30);
            } else {
                EDIT.store(false, Ordering::Relaxed); // a turn cancels the restart question
            }
        }
        P_UPDATE => {
            EDIT.store(false, Ordering::Relaxed); // a turn cancels the install question
            let old = ROW.load(Ordering::Relaxed) as i32;
            let new = (old + step).clamp(0, UPDATE_ROWS as i32 - 1);
            ROW.store(new as u32, Ordering::Relaxed);
            if new != old {
                piezo_beep(1300.0, 15);
            }
        }
        P_CONFIRM => {
            if CONFIRM_YES.swap(step > 0, Ordering::Relaxed) != (step > 0) {
                piezo_beep(if step > 0 { 1800.0 } else { 900.0 }, 25);
            }
        }
        _ => {}
    }
}
/// Where the ring's input devices are. J49_INPUT=<dir> names a directory with `event0` (the
/// click) and `event1` (the rotation) instead: the desktop emulator writes events there.
pub fn input_dev(n: u32) -> String {
    match std::env::var("J49_INPUT") {
        Ok(dir) => format!("{dir}/event{n}"),
        Err(_) => format!("/dev/input/event{n}"),
    }
}
/// The frame loop sleeps between frames (slowly when nobody is at the ring). Input wakes it at
/// once: before this the first turn after a pause waited up to half a second for the next frame.
pub static FRAME_WAKE: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());
pub fn wake_frame() {
    *FRAME_WAKE.0.lock().unwrap() = true;
    FRAME_WAKE.1.notify_all();
}
/// Sleep at most `d`, less when input comes.
fn frame_sleep(d: Duration) {
    let g = FRAME_WAKE.0.lock().unwrap();
    let (mut g, _) = FRAME_WAKE.1.wait_timeout_while(g, d, |woken| !*woken).unwrap();
    *g = false;
}
pub fn spawn_input(page: Arc<AtomicUsize>, activity: Arc<AtomicU64>) {
    // the ring's click: EV_KEY KEY_POWER on event0
    {
        let (page, activity) = (page.clone(), activity.clone());
        std::thread::spawn(move || {
            if let Ok(mut f) = File::open(input_dev(0)) {
                let mut b = [0u8; 16];
                while f.read_exact(&mut b).is_ok() {
                    let typ = u16::from_le_bytes([b[8], b[9]]);
                    let code = u16::from_le_bytes([b[10], b[11]]);
                    let val = i32::from_le_bytes([b[12], b[13], b[14], b[15]]);
                    if typ == 1 && code == 116 && val == 1 {
                        // a press on a dark screen only wakes it
                        let was_asleep = ASLEEP.load(Ordering::Relaxed);
                        activity.fetch_add(1, Ordering::Relaxed);
                        if !was_asleep {
                            click(&page);
                        }
                        wake_frame();
                    }
                }
            }
        });
    }
    // the ring's rotation: EV_REL counts on event1 (or event3 on other kernels)
    std::thread::spawn(move || {
        for dev in [input_dev(1), input_dev(3)] {
            if let Ok(mut f) = File::open(dev) {
                let mut b = [0u8; 16];
                let (mut acc, mut last_dir, mut dead) = (0i32, 0i32, 0i32);
                while f.read_exact(&mut b).is_ok() {
                    let typ = u16::from_le_bytes([b[8], b[9]]);
                    let val = i32::from_le_bytes([b[12], b[13], b[14], b[15]]);
                    if typ != 2 {
                        continue;
                    }
                    let was_asleep = ASLEEP.load(Ordering::Relaxed);
                    activity.fetch_add(1, Ordering::Relaxed);
                    if was_asleep {
                        acc = 0;
                        continue;
                    }
                    // as stock: a change of direction first has to cross a dead band, so a
                    // finger resting on the ring does not jitter
                    let d = val.signum();
                    if d != 0 && d != last_dir {
                        last_dir = d;
                        dead = ROT_HYSTERESIS;
                        acc = 0;
                    }
                    // after a rest the part of a step is not shown any more: begin anew
                    if ms_since_start().saturating_sub(RING_MOVED_MS.load(Ordering::Relaxed)) > 400 {
                        acc = 0;
                    }
                    let mut v = val;
                    if dead > 0 {
                        let eat = dead.min(v.abs());
                        dead -= eat;
                        v -= d * eat;
                    }
                    RING_TOTAL.fetch_add(-v, Ordering::Relaxed);
                    if skin().ring(&page, -v) {
                        acc = 0;
                        continue;
                    }
                    acc += v;
                    // the knob first, the rest after: where the ring is, at once
                    RING_FRAC_X1000.store(-(acc % ROT_PER_STEP) * 1000 / ROT_PER_STEP, Ordering::Relaxed);
                    RING_MOVED_MS.store(ms_since_start(), Ordering::Relaxed);
                    wake_frame();
                    while acc.abs() >= ROT_PER_STEP {
                        // positive sensor counts are counter-clockwise
                        let dir = if acc > 0 { 1 } else { -1 };
                        acc -= dir * ROT_PER_STEP;
                        turn(&page, -dir);
                    }
                    // positive counts lower the value: the knob goes the other way
                    RING_FRAC_X1000.store(-acc * 1000 / ROT_PER_STEP, Ordering::Relaxed);
                    RING_MOVED_MS.store(ms_since_start(), Ordering::Relaxed);
                    wake_frame();
                }
                return;
            }
        }
    });
}

/// The program: the command line, the panel, the threads and the frame loop, with this skin.
pub fn run(the_skin: &'static dyn Skin) {
    let _ = SKIN.set(the_skin);
    let args: Vec<String> = std::env::args().collect();
    // a skin (docs/skins.md) runs only when it was built for the same interface as the system
    if args.iter().any(|a| a == "--skin-api") {
        println!("{SKIN_API}");
        return;
    }
    if args.iter().any(|a| a == "--dump-font") {
        print!("{}", dump_font());
        return;
    }
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned());
    let dev = arg("--fb").unwrap_or_else(|| "/dev/fb0".into());
    let screen = arg("--screen").unwrap_or_else(|| "home".into());
    let state_path = arg("--state").unwrap_or_else(|| "/run/install.state".into());
    let idle_secs: u64 = arg("--idle").and_then(|s| s.parse().ok()).unwrap_or(25);
    let once = args.iter().any(|a| a == "--once");
    let install_mode = screen == "install";

    let mut f = match OpenOptions::new().read(true).write(true).open(&dev) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("j49-screen: open {dev}: {e}");
            std::process::exit(1);
        }
    };
    // Keep the panel lit: unblank now and switch off the kernel console blank timer.
    unsafe { libc::ioctl(f.as_raw_fd(), 0x4611, 0 as libc::c_int) }; // FBIOBLANK, UNBLANK
    if let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty0") {
        let _ = tty.write_all(b"\x1b[9;0]");
    }
    let len = W * H * 4;
    let mut map: Option<*mut u8> = unsafe {
        let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), 0);
        if p == libc::MAP_FAILED {
            None
        } else {
            Some(p as *mut u8)
        }
    };

    let page = Arc::new(AtomicUsize::new(match screen.as_str() {
        "menu" => P_MENU,
        "status" => P_STATUS,
        "settings" => P_SETTINGS,
        "update" => P_UPDATE,
        "install" => P_INSTALL,
        "splash" => P_SPLASH,
        "lang" => P_LANG,
        "wifi" => {
            *WIFI_SETUP.lock().unwrap() = Some(("J49-SETUP-A1B2".into(), "192.168.4.1".into()));
            P_WIFI
        }
        // a normal start begins with the start screen; a screenshot (--once) goes to the dial
        // (load_ui runs below; the style "none" is handled there)
        name => match skin().screen(name) {
            Some(p) => p,
            None if !once => P_SPLASH,
            None => P_DIAL,
        },
    }));
    let started = std::time::Instant::now();
    let act0 = WAKE.load(Ordering::Relaxed);
    load_ui();
    if SPLASH_STYLES[SPLASH_STYLE.load(Ordering::Relaxed) as usize % SPLASH_STYLES.len()] == "none" && screen != "splash" {
        let _ = page.compare_exchange(P_SPLASH, P_DIAL, Ordering::Relaxed, Ordering::Relaxed);
    }
    load_settings();
    load_thermostat();
    load_hvac_modes();
    load_debug();
    let activity = Arc::new(AtomicU64::new(0));
    skin().start(once);
    if !once {
        if WIFI.load(Ordering::Relaxed) {
            rfkill_wlan(false); // a soft block left behind must not keep WiFi off
        }
        spawn_housekeeping();
        spawn_control();
        spawn_motion_wake();
        spawn_web_confirm();
        spawn_wifi_setup();
        spawn_input(page.clone(), activity.clone());
    }
    let bl = backlight_path();
    // One frame into a file (--once, screenshots): leave the panel and its backlight alone. On
    // 30 November 2026 such a screenshot on a thermostat switched the backlight on while the
    // running screen thought the panel was asleep; it burned all night and emptied the battery.
    if !once {
        fb_blank(&f, false);
        backlight_set(&bl, BRIGHT.load(Ordering::Relaxed));
    }

    let mut seen_act = activity.load(Ordering::Relaxed);
    let mut last_active = std::time::Instant::now();
    let mut idle = false;
    let (mut lit, mut prev) = (0f32, std::time::Instant::now()); // seconds lit, for animation
    let timing = std::env::var("J49_TIMING").is_ok();
    let (mut t_n, mut t_sum, mut t_max, mut t_last) = (0u32, Duration::ZERO, Duration::ZERO, std::time::Instant::now());
    loop {
        let f0 = std::time::Instant::now();
        let a = activity.load(Ordering::Relaxed).wrapping_add(WAKE.load(Ordering::Relaxed));
        // Let go of the ring between two steps: more than half a step counts as a step, so the
        // knob goes to the nearest value, not back to the last one.
        if page.load(Ordering::Relaxed) == P_DIAL && ms_since_start().saturating_sub(RING_MOVED_MS.load(Ordering::Relaxed)) > 300 {
            let frac = RING_FRAC_X1000.swap(0, Ordering::Relaxed);
            if frac.abs() >= 500 {
                turn(&page, frac.signum());
            }
        }
        if WANT_HOME.swap(false, Ordering::Relaxed) {
            page.store(P_DIAL, Ordering::Relaxed);
            EDIT.store(false, Ordering::Relaxed);
        }
        if a != seen_act {
            seen_act = a;
            last_active = f0;
            if idle {
                idle = false;
                backlight_set(&bl, BRIGHT.load(Ordering::Relaxed));
            }
        }
        // Idle: backlight off and no drawing. The panel itself stays powered (the s6d05a1 does
        // not come back reliably from power-down). The installer screen never sleeps.
        ASLEEP.store(idle, Ordering::Relaxed);
        if !idle && !once && !install_mode && (SLEEP_NOW.swap(false, Ordering::Relaxed) || last_active.elapsed() >= Duration::from_secs(idle_secs)) {
            idle = true;
            backlight_set(&bl, 0);
            // back to the dial for the next time it lights up
            page.store(P_DIAL, Ordering::Relaxed);
            EDIT.store(false, Ordering::Relaxed);
        }
        if idle {
            frame_sleep(Duration::from_millis(150));
            prev = std::time::Instant::now(); // the animation does not jump over the sleep
            continue;
        }
        lit += f0.duration_since(prev).as_secs_f32();
        prev = f0;
        let req = PAGE_REQ.swap(u32::MAX, Ordering::Relaxed);
        if req != u32::MAX {
            page.store(req as usize, Ordering::Relaxed);
        }
        // an open web login question owns the screen
        if CONFIRM.lock().unwrap().is_some() {
            page.store(P_CONFIRM, Ordering::Relaxed);
        } else if page.load(Ordering::Relaxed) == P_CONFIRM {
            page.store(P_DIAL, Ordering::Relaxed);
        }
        // no network: the setup page takes the place of the dial until it is put away
        let setup = WIFI_SETUP.lock().unwrap().is_some();
        if setup && !WIFI_SETUP_SEEN.load(Ordering::Relaxed) && page.load(Ordering::Relaxed) == P_DIAL {
            page.store(P_WIFI, Ordering::Relaxed);
        } else if page.load(Ordering::Relaxed) == P_WIFI && !setup {
            page.store(P_DIAL, Ordering::Relaxed);
        }
        // the start screen ends by itself, or at the first touch of the ring
        if page.load(Ordering::Relaxed) == P_SPLASH && !once && (started.elapsed() >= Duration::from_millis(SPLASH_MS) || a != act0) {
            page.store(P_DIAL, Ordering::Relaxed);
        }
        // a first start: the language first, before the dial and before the WiFi setup page
        if !LANG_KNOWN.load(Ordering::Relaxed) && !once && !install_mode && matches!(page.load(Ordering::Relaxed), P_DIAL | P_WIFI) {
            let at = languages().iter().position(|(code, _)| *code == *UI_LANG.lock().unwrap()).unwrap_or(0);
            ROW.store(at as u32, Ordering::Relaxed);
            page.store(P_LANG, Ordering::Relaxed);
        }
        let splash = page.load(Ordering::Relaxed) == P_SPLASH;
        let shown = page.load(Ordering::Relaxed);
        // a skin draws every page but the installer's; a page nobody draws stays dark
        let fb = match skin().render(shown, lit) {
            Some(fb) => fb,
            None if shown == P_INSTALL => render_install(&read_install_state(&state_path)),
            None if shown == P_LANG => {
                // a skin that does not draw the question: English, and no question
                LANG_KNOWN.store(true, Ordering::Relaxed);
                save_ui();
                page.store(P_DIAL, Ordering::Relaxed);
                continue;
            }
            None => {
                let mut fb = Fb::new();
                fb.fill(c::bg());
                fb
            }
        };
        present(&fb, &mut f, &mut map, len);
        if once {
            break;
        }
        // nothing animates: draw often only while somebody is at the ring, and slower on battery
        let busy = splash || last_active.elapsed() < Duration::from_secs(3);
        let budget = match skin().fps(shown) {
            Some(fps) => Duration::from_micros(1_000_000 / fps.max(1) as u64),
            // 40 frames a second while somebody turns the ring (a frame takes about 10 ms to draw)
            None => Duration::from_millis(if busy { 25 } else if external_power() { 250 } else { 500 }),
        };
        // J49_TIMING=1: how long a frame takes to draw and to put on the panel, every 5 s
        if timing {
            let took = f0.elapsed();
            t_n += 1;
            t_sum += took;
            t_max = t_max.max(took);
            if t_last.elapsed() >= Duration::from_secs(5) {
                eprintln!("j49-screen: {t_n} frames, {:.1} ms on average, {:.1} ms at most (page {shown})", t_sum.as_secs_f32() * 1000.0 / t_n as f32, t_max.as_secs_f32() * 1000.0);
                (t_n, t_sum, t_max, t_last) = (0, Duration::ZERO, Duration::ZERO, std::time::Instant::now());
            }
        }
        if let Some(rem) = budget.checked_sub(f0.elapsed()) {
            frame_sleep(rem);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_versions() {
        assert_eq!(short_version("v2026.11.30-pre2"), "11.30-pre2");
        assert_eq!(short_version("v1.2"), "1.2");
        assert_eq!(short_version("abc"), "abc");
    }
    #[test]
    fn writer_keeps_only_the_newest() {
        let dir = std::env::temp_dir().join(format!("j49-writer-{}", std::process::id()));
        let path = dir.join("x").to_string_lossy().to_string();
        write_later(&path, "one\n".into());
        write_later(&path, "two\n".into());
        // not yet: it waits for a quiet moment; what waits counts for a reader of this program
        assert!(std::fs::read_to_string(&path).is_err());
        assert_eq!(read_pending(&path).as_deref(), Some("two\n"));
        std::thread::sleep(WRITE_QUIET + Duration::from_millis(300));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
        write_later(&path, "three\n".into());
        flush_writes();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "three\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn dial_maps_the_range() {
        assert_eq!(dial_angle(9.0), DIAL_A0);
        assert_eq!(dial_angle(32.0), DIAL_A1);
        assert!((dial_angle(20.5) - 180.0).abs() < 0.1); // the middle of the range is straight up
        // straight up is above the centre, the ends are below it
        assert!(dial_point(180.0, 100.0).1 < CY - 99.0);
        assert!(dial_point(DIAL_A0, 100.0).1 > CY && dial_point(DIAL_A0, 100.0).0 < CX);
        assert!(dial_point(DIAL_A1, 100.0).0 > CX);
    }
    #[test]
    fn font_files() {
        // the dump of the built-in font reads back as the same glyphs
        let all = parse_font(&dump_font());
        assert_eq!(all.len(), BUILTIN_CHARS.chars().count());
        for ch in BUILTIN_CHARS.chars() {
            assert_eq!(all[&ch], builtin_glyph(ch), "{ch}");
        }
        // and default.font in the repository is that dump
        assert_eq!(BUILTIN_FONTS[0].1, dump_font());
        // a font may hold a few glyphs only, and characters the built-in font lacks
        let f = parse_font("// note\nglyph 0\n.###.\n#...#\n#...#\n#...#\n#...#\n#...#\n.###.\nglyph U+00E9\n...#.\n..#..\n.###.\n#...#\n#####\n#....\n.###.\nglyph broken\n#####\n");
        assert_eq!(f.len(), 2);
        assert_eq!(f[&'0'][2], 0b10001);
        assert!(f.contains_key(&'\u{e9}'));
    }
    #[test]
    fn tunes_parse() {
        for (name, rtttl) in TUNES {
            let notes = parse_rtttl(rtttl).unwrap_or_else(|| panic!("{name} does not parse"));
            assert!(notes.iter().map(|n| n.1).sum::<u64>() <= 30_000, "{name} is too long");
        }
        assert!(parse_rtttl("ding").is_none());
    }
}

// ======================================================================================
// A QR code, for the WiFi setup page: the phone reads it and joins the access point.
// Byte mode, error correction level M, versions 1 to 5 (up to 84 bytes): enough for
// "WIFI:T:nopass;S:<name>;;" and for a short address. ISO/IEC 18004.
// ======================================================================================
pub mod qr {
    // per version 1..5 at level M: (bytes of data per block, bytes of error correction per block, blocks)
    const SHAPE: [(usize, usize, usize); 5] = [(16, 10, 1), (28, 16, 1), (44, 26, 1), (32, 18, 2), (43, 24, 2)];

    fn gf_mul(mut a: u8, mut b: u8) -> u8 {
        let mut r = 0u8;
        while b != 0 {
            if b & 1 != 0 {
                r ^= a;
            }
            let hi = a & 0x80 != 0;
            a <<= 1;
            if hi {
                a ^= 0x1d; // x^8 + x^4 + x^3 + x^2 + 1
            }
            b >>= 1;
        }
        r
    }
    /// The error correction bytes of one block (Reed-Solomon, generator of degree `n`).
    fn rs(data: &[u8], n: usize) -> Vec<u8> {
        // the generator polynomial (x - 2^0)(x - 2^1)...(x - 2^(n-1)), highest power left out
        let mut g = vec![0u8; n];
        g[n - 1] = 1;
        let mut root = 1u8;
        for _ in 0..n {
            for j in 0..n {
                g[j] = gf_mul(g[j], root);
                if j + 1 < n {
                    g[j] ^= g[j + 1];
                }
            }
            root = gf_mul(root, 2);
        }
        let mut rem = vec![0u8; n];
        for &b in data {
            let f = b ^ rem.remove(0);
            rem.push(0);
            for (r, c) in rem.iter_mut().zip(&g) {
                *r ^= gf_mul(*c, f);
            }
        }
        rem
    }
    /// The 15 format bits for level M and this mask.
    fn format_bits(mask: u32) -> u32 {
        let data = mask; // level M is 00
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        ((data << 10) | rem) ^ 0x5412
    }
    fn mask_at(mask: u32, x: usize, y: usize) -> bool {
        match mask {
            0 => (x + y) % 2 == 0,
            1 => y % 2 == 0,
            2 => x % 3 == 0,
            3 => (x + y) % 3 == 0,
            4 => (x / 3 + y / 2) % 2 == 0,
            5 => x * y % 2 + x * y % 3 == 0,
            6 => (x * y % 2 + x * y % 3) % 2 == 0,
            _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
        }
    }
    /// How bad a pattern is for a reader (the four rules of the standard). Lower is better.
    fn penalty(m: &[bool], n: usize) -> u32 {
        let at = |x: usize, y: usize| m[y * n + x];
        let mut p = 0u32;
        // runs of five or more of one colour, in rows and in columns
        for swap in [false, true] {
            for a in 0..n {
                let mut run = 1;
                for b in 1..n {
                    let (now, before) = if swap { (at(a, b), at(a, b - 1)) } else { (at(b, a), at(b - 1, a)) };
                    if now == before {
                        run += 1;
                        if run == 5 {
                            p += 3;
                        } else if run > 5 {
                            p += 1;
                        }
                    } else {
                        run = 1;
                    }
                }
            }
        }
        // blocks of two by two
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let c = at(x, y);
                if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                    p += 3;
                }
            }
        }
        // what looks like a finder pattern: 1011101 with four light modules on one side
        const A: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
        for a in 0..n {
            for b in 0..n.saturating_sub(10) {
                for swap in [false, true] {
                    let get = |k: usize| if swap { at(a, b + k) } else { at(b + k, a) };
                    if (0..11).all(|k| get(k) == A[k]) || (0..11).all(|k| get(k) == A[10 - k]) {
                        p += 40;
                    }
                }
            }
        }
        // far from half dark
        let dark = m.iter().filter(|d| **d).count();
        let pct = dark * 100 / (n * n);
        p += (pct.abs_diff(50) / 5) as u32 * 10;
        p
    }
    /// The code for `text`: its width in modules and the modules, row by row, true = dark.
    /// None when the text is longer than 84 bytes.
    pub fn encode(text: &str) -> Option<(usize, Vec<bool>)> {
        let bytes = text.as_bytes();
        let ver = (1..=5).find(|v| {
            let (d, _, b) = SHAPE[v - 1];
            bytes.len() + 2 <= d * b
        })?;
        let (dlen, eclen, blocks) = SHAPE[ver - 1];
        // the bit stream: mode 0100, eight bits of length, the bytes, 0000, then padding
        let mut data = Vec::with_capacity(dlen * blocks);
        let mut acc = 0u32;
        let mut nbits = 0;
        let mut put = |v: u32, n: u32, data: &mut Vec<u8>| {
            acc = (acc << n) | v;
            nbits += n;
            while nbits >= 8 {
                nbits -= 8;
                data.push((acc >> nbits) as u8);
            }
        };
        put(0b0100, 4, &mut data);
        put(bytes.len() as u32, 8, &mut data);
        for &b in bytes {
            put(b as u32, 8, &mut data);
        }
        put(0, 4, &mut data);
        let mut pad = [0xec, 0x11].into_iter().cycle();
        while data.len() < dlen * blocks {
            data.push(pad.next().unwrap());
        }
        // error correction per block, then the bytes of the blocks in turn
        let parts: Vec<&[u8]> = data.chunks(dlen).collect();
        let ecs: Vec<Vec<u8>> = parts.iter().map(|p| rs(p, eclen)).collect();
        let mut all = Vec::with_capacity((dlen + eclen) * blocks);
        for i in 0..dlen {
            for p in &parts {
                all.push(p[i]);
            }
        }
        for i in 0..eclen {
            for e in &ecs {
                all.push(e[i]);
            }
        }
        // the fixed patterns
        let n = 17 + 4 * ver;
        let mut m = vec![false; n * n];
        let mut fixed = vec![false; n * n];
        let set = |x: usize, y: usize, dark: bool, m: &mut Vec<bool>, fixed: &mut Vec<bool>| {
            m[y * n + x] = dark;
            fixed[y * n + x] = true;
        };
        for (cx, cy) in [(3i32, 3i32), (n as i32 - 4, 3), (3, n as i32 - 4)] {
            // a finder pattern with its light border
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x < 0 || y < 0 || x >= n as i32 || y >= n as i32 {
                        continue;
                    }
                    let d = dx.abs().max(dy.abs());
                    set(x as usize, y as usize, d != 2 && d != 4, &mut m, &mut fixed);
                }
            }
        }
        if ver >= 2 {
            // one alignment pattern, near the corner without a finder pattern
            let c = n as i32 - 7;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    set((c + dx) as usize, (c + dy) as usize, dx.abs().max(dy.abs()) != 1, &mut m, &mut fixed);
                }
            }
        }
        for i in 8..n - 8 {
            set(i, 6, i % 2 == 0, &mut m, &mut fixed);
            set(6, i, i % 2 == 0, &mut m, &mut fixed);
        }
        // the places of the format bits (filled in per mask below), and the module that is always dark
        let format_places = |bit: usize| -> [(usize, usize); 2] {
            let first = match bit {
                0..=5 => (8, bit),
                6 => (8, 7),
                7 => (8, 8),
                8 => (7, 8),
                _ => (14 - bit, 8),
            };
            let second = if bit < 8 { (n - 1 - bit, 8) } else { (8, n - 15 + bit) };
            [first, second]
        };
        for bit in 0..15 {
            for (x, y) in format_places(bit) {
                set(x, y, false, &mut m, &mut fixed);
            }
        }
        set(8, n - 8, true, &mut m, &mut fixed);
        // the data: two columns at a time from the right, up and down in turn
        let mut i = 0;
        let mut right = n as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..n {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { n - 1 - vert } else { vert };
                    if !fixed[y * n + x] && i < all.len() * 8 {
                        m[y * n + x] = (all[i >> 3] >> (7 - (i & 7))) & 1 != 0;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
        // the mask that reads best
        let mut best: Option<(u32, Vec<bool>)> = None;
        for mask in 0..8 {
            let mut t = m.clone();
            for y in 0..n {
                for x in 0..n {
                    if !fixed[y * n + x] && mask_at(mask, x, y) {
                        t[y * n + x] = !t[y * n + x];
                    }
                }
            }
            let f = format_bits(mask);
            for bit in 0..15 {
                for (x, y) in format_places(bit) {
                    t[y * n + x] = (f >> bit) & 1 != 0;
                }
            }
            let p = penalty(&t, n);
            if best.as_ref().map(|b| p < b.0).unwrap_or(true) {
                best = Some((p, t));
            }
        }
        best.map(|b| (n, b.1))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        /// `J49_QR_OUT=<file> cargo test qr_picture` writes the code as a PBM picture, to
        /// read it back with a QR reader (zbarimg).
        #[test]
        fn qr_picture() {
            let Ok(out) = std::env::var("J49_QR_OUT") else { return };
            let text = std::env::var("J49_QR_TEXT").unwrap_or_else(|_| "WIFI:T:nopass;S:J49-setup-A1B2;;".into());
            let (n, m) = encode(&text).unwrap();
            let (q, s) = (4, 6); // light border in modules, pixels per module
            let w = (n + 2 * q) * s;
            let mut pbm = format!("P1\n{w} {w}\n");
            for y in 0..w {
                for x in 0..w {
                    let (mx, my) = ((x / s) as i32 - q as i32, (y / s) as i32 - q as i32);
                    let dark = mx >= 0 && my >= 0 && (mx as usize) < n && (my as usize) < n && m[my as usize * n + mx as usize];
                    pbm.push(if dark { '1' } else { '0' });
                    pbm.push(' ');
                }
                pbm.push('\n');
            }
            std::fs::write(out, pbm).unwrap();
        }
        #[test]
        fn parts() {
            // known values: two format words, and the error correction of the well-known
            // "HELLO WORLD" example (version 1, level M)
            assert_eq!(format_bits(0), 0b101010000010010);
            assert_eq!(format_bits(5), 0b100000011001110);
            // Reed-Solomon: the known error correction of the "HELLO WORLD" 1-M example
            let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
            assert_eq!(rs(&data, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
            let (n, m) = encode("WIFI:T:nopass;S:J49-setup-A1B2;;").unwrap();
            assert_eq!((n, m.len()), (29, 29 * 29));
            // the corners of the finder patterns, the timing pattern, the dark module
            assert!(m[0] && m[6] && m[6 * 29] && m[28] && m[28 * 29] && !m[7]);
            assert!(m[6 * 29 + 8] && !m[6 * 29 + 9] && m[(29 - 8) * 29 + 8]);
            assert!(encode(&"x".repeat(84)).is_some() && encode(&"x".repeat(85)).is_none());
        }
    }
}

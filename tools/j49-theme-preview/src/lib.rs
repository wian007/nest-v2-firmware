// j49-theme-preview: the screen of the J49 thermostat in the browser, for the theme maker
// (tools/web-installer/theme.html). It draws the same Slint pages as j49-screen-slint
// (../j49-screen-slint/ui) and the same ring (../j49-screen-slint/src/ring.rs), with the
// software renderer the thermostat uses, so what the page shows is what the thermostat shows.
// The data on the pages is an example (a room of 19.4 degrees, a target of 21.5).
//
// From JavaScript (see build.sh):
//   render(theme_text, scene, lang) -> Uint8Array of 320 x 320 RGBA pixels
//   scenes() -> the names of the scenes, one per line
slint::include_modules!();

#[path = "../../j49-screen-slint/src/ring.rs"]
#[allow(dead_code)]
mod ring;
#[path = "../../j49-screen-slint/src/face.rs"]
#[allow(dead_code)]
mod face;

/// The variables a face can show, for the theme maker: name<TAB>what it is, one per line.
#[wasm_bindgen]
pub fn variables() -> String {
    face::VARS.iter().map(|(k, d)| format!("{k}\t{d}\n")).collect()
}

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel};
use slint::platform::{Platform, WindowAdapter};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

const W: usize = 320;
const DEFAULT_THEME: &str = include_str!("../../themes/default.theme");
const FONTS: [(&str, &[u8]); 2] = [("sora.ttf", include_bytes!("../../themes/fonts/sora.ttf")), ("outfit.ttf", include_bytes!("../../themes/fonts/outfit.ttf"))];
const LANGS: [(&str, &str); 2] = [("en", include_str!("../../lang/en.txt")), ("nl", include_str!("../../lang/nl.txt"))];
/// The scenes the page can show: (key, what it is).
const SCENES: [(&str, &str); 8] = [
    ("heating", "Dial, heating"),
    ("idle", "Dial, at temperature"),
    ("cool", "Dial, cooling"),
    ("auto", "Dial, mode auto (heat and cool)"),
    ("off", "Dial, heating off"),
    ("menu", "Menu"),
    ("settings", "Settings"),
    ("splash", "Start screen"),
];

#[derive(Clone, Copy)]
struct Xrgb(u32);
impl TargetPixel for Xrgb {
    fn blend(&mut self, c: PremultipliedRgbaColor) {
        let k = 255 - c.alpha as u32;
        let ch = |old: u32, new: u8| (new as u32 + old * k / 255).min(255);
        self.0 = ch((self.0 >> 16) & 255, c.red) << 16 | ch((self.0 >> 8) & 255, c.green) << 8 | ch(self.0 & 255, c.blue);
    }
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Xrgb((r as u32) << 16 | (g as u32) << 8 | b as u32)
    }
}

struct Win(Rc<MinimalSoftwareWindow>);
impl Platform for Win {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

struct State {
    win: Rc<MinimalSoftwareWindow>,
    screen: Screen,
    /// font file -> family name
    families: HashMap<String, String>,
    rows: Rc<slint::VecModel<RowData>>,
    face_rows: Rc<slint::VecModel<FaceItem>>,
}
thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

fn register(data: Vec<u8>) -> Option<String> {
    use slint::fontique_012::fontique;
    let mut collection = slint::fontique_012::shared_collection();
    let fonts = collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None);
    let ids: Vec<_> = fonts.iter().map(|f| f.0).collect();
    let name = ids.first().and_then(|id| collection.family_name(*id).map(String::from));
    collection.append_generic_families(fontique::GenericFamily::SansSerif, ids.into_iter());
    name
}

fn state() -> State {
    let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let _ = slint::platform::set_platform(Box::new(Win(win.clone())));
    win.set_size(slint::PhysicalSize::new(W as u32, W as u32));
    let screen = Screen::new().unwrap();
    screen.show().unwrap();
    let families = FONTS.iter().filter_map(|(file, data)| register(data.to_vec()).map(|f| (file.to_string(), f))).collect();
    let rows = Rc::new(slint::VecModel::default());
    State { win, screen, families, rows, face_rows: Rc::new(slint::VecModel::default()) }
}

/// key=value lines; a later file overrides an earlier one.
fn parse(text: &str, into: &mut HashMap<String, String>) {
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            into.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
}
fn rgb(m: &HashMap<String, String>, k: &str) -> u32 {
    m.get(k).and_then(|v| u32::from_str_radix(v.trim_start_matches('#'), 16).ok()).unwrap_or(0) & 0xffffff
}
fn color(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Make a font file of the themes (fonts/<file> of the site) known to the preview. Returns its
/// family name, or an empty text when it is not a font.
#[wasm_bindgen]
pub fn add_font(file: &str, data: Vec<u8>) -> String {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.get_or_insert_with(state);
        if let Some(f) = st.families.get(file) {
            return f.clone();
        }
        match register(data) {
            Some(f) => {
                st.families.insert(file.to_string(), f.clone());
                f
            }
            None => String::new(),
        }
    })
}

/// The scenes, one per line: key<TAB>description.
#[wasm_bindgen]
pub fn scenes() -> String {
    SCENES.iter().map(|(k, d)| format!("{k}\t{d}\n")).collect()
}

/// Draw one scene with a theme. Returns 320 x 320 RGBA pixels.
#[wasm_bindgen]
pub fn render(theme: &str, scene: &str, lang: &str) -> Vec<u8> {
    let mut m = HashMap::new();
    parse(DEFAULT_THEME, &mut m);
    let mut own = HashMap::new();
    parse(theme, &mut own);
    // as j49-screen reads a theme (apply_theme in tools/j49-screen/src/lib.rs): a theme is flat
    // unless it says soft, and without a second colour there is no gradient
    own.entry("style".into()).or_insert_with(|| "flat".into());
    if !own.contains_key("bg2") {
        let bg = own.get("bg").or(m.get("bg")).cloned().unwrap_or_default();
        own.insert("bg2".into(), bg);
    }
    if !own.contains_key("accent2") {
        let a = own.get("accent").or(m.get("accent")).cloned().unwrap_or_default();
        own.insert("accent2".into(), a);
    }
    m.extend(own);
    let mut words = HashMap::new();
    parse(LANGS[0].1, &mut words);
    if let Some((_, l)) = LANGS.iter().find(|(c, _)| *c == lang) {
        parse(l, &mut words);
    }
    let t = |k: &str| -> slint::SharedString { words.get(&format!("screen.{k}")).cloned().unwrap_or_else(|| k.to_uppercase()).into() };
    let decimal = words.get("locale.decimal").cloned().unwrap_or_else(|| ".".into());
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.get_or_insert_with(state);
        let soft = m.get("style").map(|v| v == "soft").unwrap_or(false);
        let dial: u32 = m.get("dial").and_then(|v| v.parse().ok()).unwrap_or(14u32).clamp(4, 40);
        let th = st.screen.global::<Theme>();
        let c = |k: &str| color(rgb(&m, k));
        th.set_bg(c("bg"));
        th.set_bg2(c("bg2"));
        th.set_surface(c("surface"));
        th.set_surface2(c("surface2"));
        th.set_line(c("line"));
        th.set_dim(c("dim"));
        th.set_text(c("text"));
        th.set_strong(c("strong"));
        th.set_accent(c("accent"));
        th.set_accent2(c("accent2"));
        th.set_heat(c("heat"));
        th.set_ok(c("ok"));
        th.set_error(c("error"));
        th.set_info(c("info"));
        th.set_soft(soft);
        th.set_dial(dial as f32);
        let fam = |k: &str| st.families.get(m.get(k).map(|s| s.as_str()).unwrap_or("")).cloned().unwrap_or_default();
        th.set_display_font(fam("font_display").into());
        th.set_text_font(fam("font_text").into());

        let (heat_mode, heating, target, room) = match scene {
            "heating" => (true, true, 21.5f32, 19.4f32),
            "idle" => (true, false, 20.0, 20.3),
            "auto" => (true, false, 19.5, 20.3),
            "cool" => (true, false, 23.0, 24.1),
            _ => (false, false, 20.0, 19.4),
        };
        // mode auto: heat below `target`, cool above `cool_to`
        let auto = scene == "auto";
        let cool = scene == "cool";
        let cool_to = 21.0f32;
        let num = |v: f32| format!("{v:.1}").replace('.', &decimal);
        let col = if !heat_mode { rgb(&m, "dim") } else if heating { rgb(&m, "heat") } else { rgb(&m, "accent") };
        let (state, state_col) = match scene {
            "heating" => (t("heating"), rgb(&m, "heat")),
            "idle" | "auto" => (t("idle"), rgb(&m, "ok")),
            "cool" => (t("cooling"), rgb(&m, "info")),
            _ => (t("off"), rgb(&m, "dim")),
        };
        let whole_rest = num(target);
        let (whole, rest) = whole_rest.split_at(whole_rest.len() - 2);
        st.screen.set_dial(DialInfo {
            target,
            has_room: true,
            room,
            heat_mode,
            heating,
            track_color: color(col),
            state: state.clone(),
            state_color: color(state_col),
            flame: heating,
            touched: false,
            whole: whole.into(),
            rest: rest.into(),
            off_text: t("off"),
            room_text: num(room).into(),
            now_text: format!("{} 48%", t("now")).into(),
            next_text: "".into(),
            busy: false,
            dots: "".into(),
            clock: "12:30".into(),
            wifi_link: 2,
            wifi_bars: 3,
            auto,
            heat_text: num(target).into(),
            cool_text: num(cool_to).into(),
            heat_label: t("heat"),
            cool_label: t("cool"),
            battery_mode: 0,
            face_battery: false,
            heat_color: color(rgb(&m, "heat")),
            cool_color: color(rgb(&m, "info")),
        });
        st.screen.set_dial_disc(slint::Image::default());
        // the face of the theme: its components with example values
        let fc = face::parse(theme);
        st.screen.set_dial_custom(!fc.is_empty());
        if !fc.is_empty() {
            let on = |b: bool| if b { "1".to_string() } else { "0".to_string() };
            let room_s = num(room);
            let var = |k: &str| -> Option<String> {
                Some(match k {
                    "target" => num(target),
                    "target_whole" => whole.to_string(),
                    "target_rest" => rest.to_string(),
                    "room" => room_s.clone(),
                    "humidity" => "48".into(),
                    "state" => state.to_string(),
                    "mode" => if heat_mode { t("heat") } else { t("off") }.to_string(),
                    "heating" => on(heating),
                    "heat_mode" => on(heat_mode),
                    "away" | "busy" | "touched" => on(false),
                    "schedule" => on(true),
                    "next" => "21:00 > 17,0".replace(',', &decimal),
                    "dots" => String::new(),
                    "clock" => "12:30".into(),
                    "date" => "30-11".into(),
                    "wifi" => on(true),
                    "wifi_bars" => "3".into(),
                    "battery" => "3.85".into(),
                    "off_text" => t("off").to_string(),
                    "now" => format!("{} 48%", t("now")),
                    "auto" => on(auto),
                    "one_target" => on(heat_mode && !auto),
                    "cool_mode" | "cooling" => on(cool),
                    "heat_label" => t("heat").to_string(),
                    "cool_label" => t("cool").to_string(),
                    "saving" | "long_sleep" => on(false),
                    "heat_to" => num(target),
                    "cool_to" => num(cool_to),
                    _ => return None,
                })
            };
            let color = |k: &str| -> Option<u32> {
                match k {
                    "state" => Some(state_col),
                    "track" => Some(col),
                    _ => m.get(k).and_then(|v| u32::from_str_radix(v.trim_start_matches('#'), 16).ok()),
                }
            };
            let ctx = face::Ctx { var: &var, color: &color, room: Some(room), dial: dial as f32, ring_r: fc.ring.map(|r| r.r).unwrap_or(152.0) };
            let rows: Vec<FaceItem> = fc.items.iter().map(|s| face::to_slint(&face::resolve(s, &ctx))).collect();
            st.face_rows.set_vec(rows);
            st.screen.set_dial_items(st.face_rows.clone().into());
        }
        st.screen.set_dial_capture(false);
        let row = |label: slint::SharedString, value: slint::SharedString, c: u32, selected: bool| RowData { label, value, value_color: color(c), selected, editing: false, wait: false };
        let (ok, dim, text) = (rgb(&m, "ok"), rgb(&m, "dim"), rgb(&m, "text"));
        let page = match scene {
            "menu" | "settings" => {
                let rows: Vec<RowData> = if scene == "menu" {
                    vec![
                        row(t("mode"), t("heat"), rgb(&m, "heat"), false),
                        row(t("schedule"), t("on"), ok, true),
                        row(t("away"), t("off"), dim, false),
                        row(t("status"), ">".into(), dim, false),
                        row(t("settings"), ">".into(), dim, false),
                        row(t("back"), "".into(), dim, false),
                    ]
                } else {
                    vec![
                        row(t("brightness"), "83%".into(), text, false),
                        row(t("volume"), "5".into(), text, false),
                        row(t("wifi"), t("on"), ok, false),
                        row(t("hotspot"), t("off"), dim, false),
                        row(t("cool_mqtt"), t("off"), dim, false),
                        row(t("updates"), ">".into(), dim, false),
                        row(t("restart"), "".into(), rgb(&m, "error"), true),
                        row(t("back"), "".into(), dim, false),
                    ]
                };
                st.rows.set_vec(rows);
                st.screen.set_list(ListInfo {
                    title: if scene == "menu" { t("menu") } else { t("settings") },
                    hint: if scene == "menu" { t("turn_move_click_choose") } else { t("click_change_turn_value") },
                    rows: st.rows.clone().into(),
                    above: false,
                    below: false,
                });
                1
            }
            "splash" => {
                st.screen.set_splash(SplashInfo {
                    progress: 1.0,
                    title: m.get("splash_text").cloned().unwrap_or_else(|| "J49".into()).chars().take(8).collect::<String>().into(),
                    subtitle: t("thermostat"),
                    version: "".into(),
                    flame: false,
                    logo: slint::Image::default(),
                });
                4
            }
            _ => 0,
        };
        st.screen.set_page(page);
        st.win.request_redraw();
        let mut buf = vec![Xrgb(0); W * W];
        st.win.draw_if_needed(|r| {
            r.render(&mut buf, W);
        });
        let mut frame: Vec<u32> = buf.iter().map(|p| p.0).collect();
        if page == 0 && (fc.is_empty() || fc.ring.is_some()) {
            let mut ring = ring::Ring::new(dial, fc.ring.map(|r| r.r).unwrap_or(152.0));
            let a = 45.0 + (target.clamp(9.0, 32.0) - 9.0) / 23.0 * 270.0;
            let ang = |t: f32| 45.0 + (t.clamp(9.0, 32.0) - 9.0) / 23.0 * 270.0;
            let s2 = rgb(&m, "surface2");
            let (hc, cc) = (rgb(&m, "heat"), rgb(&m, "info"));
            let waiting = |c: u32| ring::mix(s2, c, 0.75);
            let arc = |angle: f32, color: u32, knob: u32| Some(ring::Arc { angle, color, knob });
            let (low, high) = if !heat_mode {
                (None, None)
            } else if auto {
                (arc(a, waiting(hc), hc), arc(ang(cool_to), waiting(cc), cc))
            } else if cool {
                (None, arc(a, cc, cc))
            } else {
                (arc(a, if heating { col } else { waiting(col) }, col), None)
            };
            let rs = ring::RingState { low, high, surface2: s2, strong: rgb(&m, "strong"), bg: rgb(&m, "bg"), bg2: rgb(&m, "bg2"), soft };
            ring.draw(&mut frame, &rs, true);
        }
        let mut out = Vec::with_capacity(W * W * 4);
        for p in frame {
            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draws_every_scene() {
        for (k, _) in SCENES {
            let px = render("accent=ff0000\nstyle=flat\n", k, "nl");
            assert_eq!(px.len(), W * W * 4);
            // not one colour all over
            assert!(px.chunks(4).any(|c| c != &px[0..4]), "{k} is empty");
        }
    }
    #[test]
    fn draws_a_face() {
        let face = "style=soft\nitem=disc r=110\nitem=ring r=150\nitem=roomtick\nitem=text x=0 y=100 w=320 size=64 font=display color=strong value={target}\nitem=icon icon=flame x=152 y=60 size=16 show={heating}\nitem=bar x=110 y=200 w=100 h=6 value={humidity} color=info\n";
        let a = render(face, "heating", "en");
        let b = render("style=soft\n", "heating", "en");
        assert_ne!(a, b);
    }
    /// J49_DUMP=<dir> cargo test dump -- --ignored: every scene of the default theme as a PPM file
    #[test]
    #[ignore]
    fn dump() {
        let dir = std::env::var("J49_DUMP").unwrap();
        for (k, _) in SCENES {
            // J49_FONT_DIR: the fonts the theme names, from that folder (as the theme maker loads them)
            if let Ok(dir) = std::env::var("J49_FONT_DIR") {
                for e in std::fs::read_dir(&dir).unwrap().flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if n.ends_with(".ttf") {
                        add_font(&n, std::fs::read(e.path()).unwrap());
                    }
                }
            }
            let px = render(&std::env::var("J49_THEME_TEXT").unwrap_or_default(), k, "nl");
            let mut f = format!("P6 {W} {W} 255\n").into_bytes();
            for c in px.chunks(4) {
                f.extend_from_slice(&c[..3]);
            }
            std::fs::write(format!("{dir}/{k}.ppm"), f).unwrap();
        }
    }
}

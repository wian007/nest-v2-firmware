// j49-screen with Slint: a skin of the j49-screen program (tools/j49-screen/src/lib.rs). The
// program keeps what it did: the ring, sleep, the control FIFO, the web login. This file only
// draws the pages. The look is in ui/*.slint; colours, dial thickness and the two fonts come from
// the theme (tools/themes/*.theme).
use j49_screen::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel};
use slint::platform::{Platform, WindowAdapter};
use std::cell::RefCell;
use std::rc::Rc;

slint::include_modules!();
mod ring;
#[allow(dead_code)]
mod face;

// The fonts that are always there, so the screen has text even when no font file is installed.
const FALLBACK_DISPLAY: &[u8] = include_bytes!("../../themes/fonts/sora.ttf");
const FALLBACK_TEXT: &[u8] = include_bytes!("../../themes/fonts/outfit.ttf");

/// XRGB8888, the format of /dev/fb0 on the panel (and of `Fb`).
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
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

struct Ui {
    win: Rc<MinimalSoftwareWindow>,
    screen: Screen,
    buf: Vec<Xrgb>,
    /// theme name and font files that are applied
    applied: String,
    display_family: String,
    text_family: String,
    /// The rows of the list pages, kept: a row that did not change is not drawn again
    list_rows: Rc<slint::VecModel<RowData>>,
    /// the ring of the dial, drawn by the program (ring.rs); Some on the dial page
    ring: Option<ring::Ring>,
    ring_state: Option<ring::RingState>,
    /// where the knob is drawn: at once where the ring is while it turns, and gliding to the
    /// value after it was let go (no jump)
    knob: Option<(f32, std::time::Instant)>,
    /// the face of the theme (its components), empty for the built-in dial
    face: face::Face,
    face_rows: Rc<slint::VecModel<FaceItem>>,
}
thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

fn color(rgb: u32) -> slint::Color {
    slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Register a font file and return the name of its family.
fn register(data: Vec<u8>) -> Option<String> {
    use slint::fontique_012::fontique;
    let mut collection = slint::fontique_012::shared_collection();
    let fonts = collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None);
    let ids: Vec<_> = fonts.iter().map(|f| f.0).collect();
    let name = ids.first().and_then(|id| collection.family_name(*id).map(String::from));
    // no system fonts on the device: text without a family falls back to what was registered
    collection.append_generic_families(fontique::GenericFamily::SansSerif, ids.into_iter());
    name
}

/// A font file of the theme: the user's own, then the installed one.
fn font_file(name: &str) -> Option<Vec<u8>> {
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return None;
    }
    data_dirs().iter().find_map(|d| std::fs::read(format!("{d}/themes/fonts/{name}")).ok())
}

impl Ui {
    fn new() -> Ui {
        // ReusedBuffer: only what changed is drawn again (the panel buffer is kept between
        // frames). With NewBuffer every frame drew the whole screen: 35 to 90 ms on the J49.
        let win = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint::platform::set_platform(Box::new(Win(win.clone()))).expect("platform");
        win.set_size(slint::PhysicalSize::new(320, 320));
        let display_family = register(FALLBACK_DISPLAY.to_vec()).unwrap_or_default();
        let text_family = register(FALLBACK_TEXT.to_vec()).unwrap_or_default();
        let screen = Screen::new().expect("screen");
        screen.show().expect("show");
        Ui { win, screen, buf: vec![Xrgb(0); W * H], applied: String::new(), display_family, text_family, list_rows: Rc::new(slint::VecModel::default()), ring: None, ring_state: None, knob: None, face: face::Face::default(), face_rows: Rc::new(slint::VecModel::default()) }
    }

    /// Colours, dial thickness and fonts of the theme, when the theme has changed.
    fn theme(&mut self) {
        let name = UI_THEME.lock().unwrap().clone();
        let (fd, ft) = (FONT_DISPLAY.lock().unwrap().clone(), FONT_TEXT.lock().unwrap().clone());
        let face_text = FACE_LINES.lock().unwrap().clone();
        let face_name = face_current();
        let key = format!("{name}|{fd}|{ft}|{}|{face_name}|{face_text}", (0..15).map(|i| c::get(i).to_string()).collect::<Vec<_>>().join(","));
        if key == self.applied {
            return;
        }
        self.applied = key;
        // a theme font is registered once; a font that is missing leaves the built-in one
        let family = |file: &str, current: &str| font_file(file).and_then(register).unwrap_or_else(|| current.to_string());
        let display = family(&fd, &self.display_family);
        let text = family(&ft, &self.text_family);
        let th = self.screen.global::<Theme>();
        th.set_bg(color(c::bg()));
        th.set_surface(color(c::surface()));
        th.set_surface2(color(c::surface2()));
        th.set_line(color(c::line()));
        th.set_dim(color(c::dim()));
        th.set_text(color(c::text()));
        th.set_strong(color(c::strong()));
        th.set_accent(color(c::accent()));
        th.set_heat(color(c::heat()));
        th.set_ok(color(c::ok()));
        th.set_error(color(c::error()));
        th.set_info(color(c::info()));
        th.set_bg2(color(c::bg2()));
        th.set_accent2(color(c::accent2()));
        th.set_soft(c::SOFT.load(std::sync::atomic::Ordering::Relaxed));
        th.set_dial(c::DIAL.load(std::sync::atomic::Ordering::Relaxed) as f32);
        th.set_display_font(display.into());
        th.set_text_font(text.into());
        self.face = face::parse_named(&face_text, &face_name);
        self.screen.set_dial_custom(!self.face.is_empty());
        self.screen.set_dial_items(self.face_rows.clone().into());
        self.ring = None;
        self.face_items(None);
        self.capture_disc();
    }

    /// Draw the dial page with nothing on it and keep that as an image: the background of the
    /// dial for this theme (dial.slint, `disc`).
    fn capture_disc(&mut self) {
        let s = &self.screen;
        s.set_dial_disc(slint::Image::default());
        s.set_dial_capture(true);
        s.set_dial(DialInfo::default());
        s.set_page(0);
        self.win.request_redraw();
        let mut tmp = vec![Xrgb(0); W * H];
        self.win.draw_if_needed(|r| {
            r.render(&mut tmp, W);
        });
        let mut img = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(W as u32, H as u32);
        for (d, p) in img.make_mut_slice().iter_mut().zip(&tmp) {
            *d = slint::Rgb8Pixel { r: (p.0 >> 16) as u8, g: (p.0 >> 8) as u8, b: p.0 as u8 };
        }
        s.set_dial_disc(slint::Image::from_rgb8(img));
        s.set_dial_capture(false);
        // the next frame is drawn whole, with the image
        self.win.request_redraw();
        self.ring_state = None;
    }

    fn list(&self, p: ListPage) {
        let rows: Vec<RowData> = p
            .rows
            .into_iter()
            .map(|r| RowData { label: r.label.into(), value: r.value.into(), value_color: color(r.color), selected: r.selected, editing: r.editing, wait: r.wait })
            .collect();
        // the same model, changed row by row: a new model every frame made the whole list new
        use slint::Model;
        if self.list_rows.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                if self.list_rows.row_data(i).as_ref() != Some(&r) {
                    self.list_rows.set_row_data(i, r);
                }
            }
        } else {
            self.list_rows.set_vec(rows);
        }
        self.screen.set_list(ListInfo { title: p.title.into(), hint: p.hint.into(), rows: self.list_rows.clone().into(), above: p.above, below: p.below });
        self.screen.set_page(1);
    }

    /// The angle of the knob: between two steps it follows the ring (half a degree a step);
    /// after a rest it glides to the value in about a tenth of a second.
    fn knob_angle(&mut self, target: f32, heat_mode: bool) -> f32 {
        let want = dial_angle(target + if heat_mode { ring_frac(300) * 0.5 } else { 0.0 });
        let now = std::time::Instant::now();
        let turning = ms_since_start().saturating_sub(RING_MOVED_MS.load(std::sync::atomic::Ordering::Relaxed)) <= 300;
        let a = match self.knob {
            Some((a, t)) if !turning => {
                let k = 1.0 - (-(now - t).as_secs_f32() / 0.035).exp();
                let n = a + (want - a) * k;
                if (want - n).abs() < 0.05 { want } else { n }
            }
            _ => want,
        };
        self.knob = Some((a, now));
        a
    }

    /// The components of the face with the values of now (None: the values of an empty dial,
    /// for the background image).
    fn face_items(&mut self, d: Option<&DialData>) {
        if self.face.is_empty() {
            return;
        }
        let o = std::sync::atomic::Ordering::Relaxed;
        let busy = busy_text();
        let date = local_now().map(|(_, day, mon, _, _)| format!("{day}-{}", mon + 1)).unwrap_or_default();
        let on = |b: bool| if b { "1".to_string() } else { "0".to_string() };
        let var = |k: &str| -> Option<String> {
            let d = d?;
            Some(match k {
                "target" => format!("{}{}", d.whole, d.rest),
                "target_whole" => d.whole.clone(),
                "target_rest" => d.rest.clone(),
                "room" => d.room_text.clone(),
                "humidity" => d.room.map(|r| format!("{:.0}", r.1)).unwrap_or_default(),
                "state" => d.state.clone(),
                "mode" => if d.heat_mode { t("screen.heat") } else { t("screen.off") }.to_string(),
                "heating" => on(d.heating),
                "heat_mode" => on(d.heat_mode),
                "away" => on(AWAY.load(o)),
                "schedule" => on(SCHEDULE_ON.load(o)),
                "touched" => on(d.touched),
                "next" => busy.clone().or(d.next_text.clone()).unwrap_or_default(),
                "busy" => on(busy.is_some()),
                "dots" => if busy.is_some() { wait_dots().to_string() } else { String::new() },
                "clock" => d.clock.clone().unwrap_or_default(),
                "date" => date.clone(),
                "wifi" => on(d.wifi_link > 0),
                "wifi_bars" => d.wifi_bars.to_string(),
                "battery" => batt_mv().map(|mv| format!("{}.{:02}", mv / 1000, (mv % 1000) / 10)).unwrap_or_default(),
                "off_text" => t("screen.off").to_string(),
                "now" => d.now_text.clone(),
                "auto" => on(d.auto),
                "one_target" => on(d.heat_mode && !d.auto),
                "cool_mode" => on(d.cool_mode),
                "cooling" => on(d.cooling),
                "heat_label" => t("screen.heat").to_string(),
                "cool_label" => t("screen.cool").to_string(),
                "saving" => on(d.battery_mode > 0),
                "long_sleep" => on(d.battery_mode == 2),
                "heat_to" => d.heat_text.clone(),
                "cool_to" => d.cool_text.clone(),
                _ => return None,
            })
        };
        let state_col = d.map(|d| d.state_col).unwrap_or(c::dim());
        let track = d.map(|d| d.col).unwrap_or(c::accent());
        let color = |k: &str| -> Option<u32> {
            Some(match k {
                "state" => state_col,
                "track" => track,
                _ => c::get(c::KEYS.iter().position(|n| *n == k)?),
            } & 0xffffff)
        };
        let ctx = face::Ctx { var: &var, color: &color, room: d.and_then(|d| d.room.map(|r| r.0)), dial: c::DIAL.load(o) as f32, ring_r: self.face.ring.map(|r| r.r).unwrap_or(152.0) };
        let rows: Vec<FaceItem> = self.face.items.iter().map(|s| face::to_slint(&face::resolve(s, &ctx))).collect();
        use slint::Model;
        if self.face_rows.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                if self.face_rows.row_data(i).as_ref() != Some(&r) {
                    self.face_rows.set_row_data(i, r);
                }
            }
        } else {
            self.face_rows.set_vec(rows);
        }
    }

    fn dial(&mut self) {
        let d = dial_data();
        let o = std::sync::atomic::Ordering::Relaxed;
        let ta = self.knob_angle(d.target, d.heat_mode);
        // Heating fills the ring from the left up to its target, cooling from the right down to
        // its target. An arc that runs now is in its full colour, one that waits a bit paler;
        // in mode auto the side that does not run while the other one does is faint.
        let s2 = c::surface2();
        let (heat_c, cool_c) = (c::heat(), c::info());
        let waiting = |col: u32| ring::mix(s2, col, 0.75);
        let faint = |col: u32| ring::mix(s2, col, 0.3);
        let arc = |angle: f32, color: u32, knob: u32| Some(ring::Arc { angle, color, knob });
        let (low, high) = if !d.heat_mode {
            (None, None)
        } else if d.auto {
            // the cool knob keeps its distance to the heat knob while that one glides
            let ca = ta + dial_angle(d.cool_to) - dial_angle(d.heat_to);
            let (hc, hk) = if d.heating { (heat_c, heat_c) } else if d.cooling { (faint(heat_c), faint(heat_c)) } else { (waiting(heat_c), heat_c) };
            let (cc, ck) = if d.cooling { (cool_c, cool_c) } else if d.heating { (faint(cool_c), faint(cool_c)) } else { (waiting(cool_c), cool_c) };
            (arc(ta, hc, hk), arc(ca, cc, ck))
        } else if d.cool_mode {
            (None, arc(ta, if d.cooling { cool_c } else { waiting(cool_c) }, cool_c))
        } else {
            (arc(ta, if d.heating { d.col } else { waiting(d.col) }, d.col), None)
        };
        self.ring_state = Some(ring::RingState { low, high, surface2: s2, strong: c::strong(), bg: c::bg(), bg2: c::bg2(), soft: c::SOFT.load(o) });
        if !self.face.is_empty() {
            self.face_items(Some(&d));
            if self.face.ring.is_none() {
                self.ring_state = None; // a face without a ring
            }
        }
        self.screen.set_dial(DialInfo {
            target: d.target,
            has_room: d.room.is_some(),
            room: d.room.map(|r| r.0).unwrap_or(0.0),
            heat_mode: d.heat_mode,
            heating: d.heating,
            track_color: color(d.col),
            state: d.state.into(),
            state_color: color(d.state_col),
            flame: d.flame,
            touched: d.touched,
            whole: d.whole.into(),
            rest: d.rest.into(),
            off_text: t("screen.off").into(),
            room_text: d.room_text.into(),
            now_text: d.now_text.into(),
            busy: busy_text().is_some(),
            dots: if busy_text().is_some() { wait_dots().into() } else { Default::default() },
            // mode auto shows both targets itself: the line below has only the schedule
            next_text: busy_text().or(if d.auto { d.sched_text } else { d.next_text }).unwrap_or_default().into(),
            clock: d.clock.unwrap_or_default().into(),
            wifi_link: d.wifi_link,
            wifi_bars: d.wifi_bars,
            auto: d.auto,
            heat_text: d.heat_text.into(),
            cool_text: d.cool_text.into(),
            heat_label: t("screen.heat").into(),
            cool_label: t("screen.cool").into(),
            // the side that does not run while the other one does: grey
            battery_mode: d.battery_mode as i32,
            face_battery: self.face.items.iter().any(|s| s.kind == "icon" && s.p.get("icon").map(|i| i == "battery").unwrap_or(false)),
            heat_color: color(if d.cooling { c::dim() } else { c::heat() }),
            cool_color: color(if d.heating { c::dim() } else { c::info() }),
        });
        self.screen.set_page(0);
    }

    fn splash(&self, lit: f32) {
        let rel = std::fs::read_to_string("/etc/j49-release").unwrap_or_default();
        let version = rel.lines().find_map(|l| l.strip_prefix("commit=")).map(|v| v.trim().chars().take(8).collect::<String>().to_uppercase()).unwrap_or_default();
        let style = SPLASH_STYLES[SPLASH_STYLE.load(std::sync::atomic::Ordering::Relaxed) as usize % SPLASH_STYLES.len()];
        let flame = style == "flame";
        self.screen.set_splash(SplashInfo {
            progress: if ONCE.load(std::sync::atomic::Ordering::Relaxed) { 1.0 } else { lit / (SPLASH_MS as f32 / 1000.0 * 0.8) },
            title: SPLASH_TITLE.lock().unwrap().clone().into(),
            subtitle: t("screen.thermostat").into(),
            version: version.into(),
            flame,
            logo: if style == "logo" { logo() } else { slint::Image::default() },
        });
        self.screen.set_page(4);
    }
}

/// J49_TIMING=1: where the time of a frame goes (Slint, the ring, the copy into an Fb), every 5 s.
fn split_timing(slint: std::time::Duration, ring: std::time::Duration, copy: std::time::Duration) {
    use std::cell::Cell;
    thread_local!(static T: Cell<(u32, f32, f32, f32, f32, Option<std::time::Instant>)> = const { Cell::new((0, 0.0, 0.0, 0.0, 0.0, None)) });
    if std::env::var_os("J49_TIMING").is_none() {
        return;
    }
    T.with(|t| {
        let (mut n, mut a, mut b, mut c, mut mx, last) = t.get();
        let last = last.unwrap_or_else(std::time::Instant::now);
        let ms = |d: std::time::Duration| d.as_secs_f32() * 1000.0;
        n += 1;
        a += ms(slint);
        b += ms(ring);
        c += ms(copy);
        mx = mx.max(ms(slint));
        if last.elapsed().as_secs() >= 5 {
            let k = n as f32;
            eprintln!("j49-screen: split of {n} frames: slint {:.1} ms (at most {mx:.1}), ring {:.1} ms, copy {:.1} ms", a / k, b / k, c / k);
            t.set((0, 0.0, 0.0, 0.0, 0.0, Some(std::time::Instant::now())));
        } else {
            t.set((n, a, b, c, mx, Some(last)));
        }
    });
}

/// The flag of a language for the language question (tools/logo/flags: width, height, RGBA).
/// An empty image for a language that has none.
fn flag(code: &str) -> slint::Image {
    let d: &[u8] = match code {
        "en" => include_bytes!("flag-en.rgba"),
        "nl" => include_bytes!("flag-nl.rgba"),
        _ => return slint::Image::default(),
    };
    let (w, h) = (u16::from_le_bytes([d[0], d[1]]) as u32, u16::from_le_bytes([d[2], d[3]]) as u32);
    slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&d[4..], w, h))
}

/// The QR code that lets a phone join the setup access point (it has no password): dark on
/// white, four pixels to a module, with the light border a reader needs. Made once per name.
fn wifi_qr(ssid: &str) -> slint::Image {
    thread_local!(static LAST: std::cell::RefCell<(String, slint::Image)> = Default::default());
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        if l.0 != ssid || l.1.size().width == 0 {
            // in a WIFI: text these characters of the name are written with a backslash
            let name: String = ssid.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
            let image = j49_screen::qr::encode(&format!("WIFI:T:nopass;S:{name};;"))
                .map(|(n, m)| {
                    let (border, px) = (3usize, 4usize);
                    let w = (n + 2 * border) * px;
                    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w as u32, w as u32);
                    for (i, p) in buf.make_mut_bytes().chunks_exact_mut(4).enumerate() {
                        let (x, y) = ((i % w) / px, (i / w) / px);
                        let dark = x >= border && y >= border && x < n + border && y < n + border && m[(y - border) * n + x - border];
                        p.copy_from_slice(if dark { &[10, 12, 16, 255] } else { &[255, 255, 255, 255] });
                    }
                    slint::Image::from_rgba8(buf)
                })
                .unwrap_or_default();
            *l = (ssid.to_string(), image);
        }
        l.1.clone()
    })
}

/// The logo of the start screen, from src/logo.bin (made by tools/logo/make.py: "J49L", width,
/// height, 16 colours RGBA, then runs: high four bits = length - 1, low four bits = colour).
fn logo() -> slint::Image {
    thread_local!(static LOGO: slint::Image = {
        let d: &[u8] = include_bytes!("logo.bin");
        let (w, h) = (u16::from_le_bytes([d[4], d[5]]) as u32, u16::from_le_bytes([d[6], d[7]]) as u32);
        let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
        let mut out = buf.make_mut_bytes().chunks_exact_mut(4);
        for run in &d[72..] {
            let c = &d[8 + (run & 15) as usize * 4..][..4];
            for _ in 0..=(run >> 4) {
                if let Some(px) = out.next() {
                    px.copy_from_slice(c);
                }
            }
        }
        slint::Image::from_rgba8(buf)
    });
    LOGO.with(|l| l.clone())
}

/// One frame is drawn (a screenshot): the start screen is shown finished.
static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct SlintSkin;
impl Skin for SlintSkin {
    fn start(&self, once: bool) {
        ONCE.store(once, std::sync::atomic::Ordering::Relaxed);
    }
    fn render(&self, page: usize, lit: f32) -> Option<Fb> {
        // the clock of Slint's animations (the ring that follows the target) moves with the frames
        slint::platform::update_timers_and_animations();
        UI.with(|cell| {
            let mut guard = cell.borrow_mut();
            let ui = guard.get_or_insert_with(Ui::new);
            ui.theme();
            if page != P_DIAL {
                ui.knob = None; // back on the dial the knob starts at the value, not where it was
            }
            match page {
                P_DIAL => ui.dial(),
                P_MENU => ui.list(menu_page()),
                P_STATUS => ui.list(status_page()),
                P_SETTINGS => ui.list(settings_page()),
                P_UPDATE => ui.list(update_page()),
                P_LANG => {
                    let row = ROW.load(std::sync::atomic::Ordering::Relaxed) as usize;
                    let items: Vec<LangItem> = languages()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (code, name))| LangItem { flag: flag(&code), code: code.to_uppercase().into(), name: name.into(), selected: i == row })
                        .collect();
                    ui.screen.set_lang(LangInfo {
                        title: t("screen.language").into(),
                        hint: t("screen.turn_move_click_choose").into(),
                        items: std::rc::Rc::new(slint::VecModel::from(items)).into(),
                    });
                    ui.screen.set_page(5);
                }
                P_SPLASH => ui.splash(lit),
                P_CONFIRM => {
                    let d = confirm_data()?;
                    ui.screen.set_confirm(ConfirmInfo {
                        title: t("screen.web_login").into(),
                        question: t("screen.is_this_the_code_in_your_browser").into(),
                        code: d.code.into(),
                        from_text: format!("{} {}", t("screen.from"), d.ip).into(),
                        refuse: t("screen.refuse").into(),
                        allow: t("screen.allow").into(),
                        hint: t("screen.turn_choose_click_ok").into(),
                        yes: d.yes,
                        left_pct: d.left_pct,
                    });
                    ui.screen.set_page(2);
                }
                P_WIFI => {
                    let (ssid, ip) = WIFI_SETUP.lock().unwrap().clone().unwrap_or_default();
                    ui.screen.set_wifi(WifiInfo {
                        title: t("screen.wifi_setup").into(),
                        scan: t("screen.scan_or_connect").into(),
                        qr: wifi_qr(&ssid),
                        ssid: ssid.into(),
                        ip: format!("http://{ip}/").into(),
                        click: t("screen.click_for_dial").into(),
                    });
                    ui.screen.set_page(3);
                }
                // the installer's screen and pages of other skins: the program's own frame
                _ => return None,
            }
            let t0 = std::time::Instant::now();
            // what Slint drew: when it reaches the ring, the ring is painted whole again
            let mut drawn: Option<(i32, i32, u32, u32)> = None;
            ui.win.draw_if_needed(|r| {
                let region = r.render(&mut ui.buf, W);
                let (o, sz) = (region.bounding_box_origin(), region.bounding_box_size());
                drawn = Some((o.x, o.y, sz.width, sz.height));
            });
            let t1 = std::time::Instant::now();
            // the ring of the dial, over what Slint drew (ring.rs)
            if page == P_DIAL {
                let dial = c::DIAL.load(std::sync::atomic::Ordering::Relaxed);
                let r_out = ui.face.ring.map(|r| r.r).unwrap_or(152.0);
                if ui.ring.as_ref().map(|r| r.dial() != dial || r.r_out() != r_out).unwrap_or(true) {
                    ui.ring = Some(ring::Ring::new(dial, r_out));
                }
                if let (Some(r), Some(st)) = (ui.ring.as_mut(), ui.ring_state.as_ref()) {
                    // Xrgb is a u32 (repr transparent)
                    let frame = unsafe { std::slice::from_raw_parts_mut(ui.buf.as_mut_ptr() as *mut u32, ui.buf.len()) };
                    // the ring lies outside the radius 152 - dial - 4: a box inside that circle
                    // did not touch it
                    let inner = r_out - dial as f32 - 4.0;
                    let touched = drawn.map(|(x, y, w, h)| {
                        let far = |px: i32, py: i32| (((px - 160).pow(2) + (py - 160).pow(2)) as f32).sqrt() >= inner;
                        w > 0 && h > 0 && (far(x, y) || far(x + w as i32, y) || far(x, y + h as i32) || far(x + w as i32, y + h as i32))
                    });
                    r.draw(frame, st, touched.unwrap_or(false));
                }
            }
            let t2 = std::time::Instant::now();
            let fb = Fb { buf: ui.buf.iter().map(|p| 0xFF00_0000 | p.0).collect() };
            split_timing(t1 - t0, t2 - t1, t2.elapsed());
            Some(fb)
        })
    }
}

fn main() {
    run(&SlintSkin);
}

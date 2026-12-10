// j49-sleep: let the head unit suspend when nothing needs it (docs/sleep-j49.md).
//
//   j49-sleep run      the service
//   j49-sleep on|off   allow or forbid sleeping (same as the switch on the web page and in MQTT)
//   j49-sleep status   what it is doing and why
//
// Sleeping is ON unless /var/lib/j49/sleep says enabled=off. It only sleeps when:
// the panel is asleep, the heating neither runs nor is about to, nobody is logged in over SSH,
// the web page was not used in the last minute and no login question is open.
//
// One sleep: wake patterns into the WiFi chip (MQTT broker, web page, SSH), backplate into its
// quiet mode through bpd (wake on its timer, on temperature, and on motion if wanted), RTC alarm
// as the safety net, then "mem" to /sys/power/state. Afterwards it tells bpd to talk again and
// records what woke the board.
//
// Settings in /var/lib/j49/sleep (key=value): enabled=on|off, idle=<s awake after a wake, 20>,
// max=<longest sleep in s, 1500>, max_heat=<longest sleep while the mode is "heat", 300>,
// wifi_elp=off|on (off: keep the WiFi chip out of its deepest sleep state, see wifi_no_elp),
// wake=mqtt,web,ssh (what may wake the head unit over WiFi; any of the three, or none),
// low_batt=<volts, 3.60; 0 = never>: below it the battery saving mode (see saving()),
// long_batt=<volts, 3.50; 0 = never>: below it the long sleep (see long_sleep()),
// trend=on|off (on): the battery trend over 4 hours, and what is done when it falls
// (see Trend), trend_long_batt=<volts, 3.70>: falling and below this: the long sleep,
// motion=near|on|off: what movement wakes the head unit.
// near (the default): only somebody close to the thermostat (the near sensor). on: also movement
// anywhere in the room (the far sensor), which on a wall in a living room is most of the evening.
// off: no movement at all, only the ring.
mod arp;
use std::collections::HashMap;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

const SETTINGS: &str = "/var/lib/j49/sleep";
const STATE: &str = "/run/j49-sleep.state";
const TTY_WAKE: &str = "/sys/devices/platform/68000000.ocp/49020000.serial/tty/ttyS2/power/wakeup";
const RTC_ALARM: &str = "/sys/class/rtc/rtc0/wakealarm";
/// With the heating in mode "heat" the room can cool below the target while we sleep, or reach
/// it while the heat is on; the control loop must look again at least this often. The backplate
/// is asked to wake us when the temperature changes, but how well it does that is not measured
/// yet (the log line of every wake says what it saw); until then this stays short.
const MAX_SLEEP_HEATING: u64 = 300; // the default of max_heat=
// wake mask bits of the backplate (docs/backplate-protocol.md)
const WAKE_TIMER: u16 = 0x0001;
const WAKE_TEMPERATURE: u16 = 0x0004;
const WAKE_PIR: u16 = 0x0008;
const WAKE_NEAR_PIR: u16 = 0x0080;

fn kv_text(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split('#').next().unwrap_or("").split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}
fn kv(path: &str) -> HashMap<String, String> {
    kv_text(&std::fs::read_to_string(path).unwrap_or_default())
}
fn unix_now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn num(m: &HashMap<String, String>, k: &str) -> Option<u64> {
    m.get(k).and_then(|v| v.parse().ok())
}
/// Seconds since a file was last written, None when it is not there.
fn age(path: &str) -> Option<u64> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs())
}

struct Cfg {
    enabled: bool,
    idle: u64,
    max: u64,
    max_heat: u64, // longest sleep while the mode is "heat"
    wifi_elp: bool, // let the WiFi chip use its deepest sleep state in suspend
    motion: bool,     // any movement sensor wakes
    motion_far: bool, // also the far one (the whole room)
    low_batt: f32,    // the saving mode starts below this battery voltage (0: never)
    long_batt: f32,   // the long sleep starts below this battery voltage (0: never)
    trend: bool,      // act on a falling battery trend
    trend_long_batt: f32, // falling and below this: the long sleep
}
fn read_cfg() -> Cfg {
    let m = kv(SETTINGS);
    Cfg {
        enabled: m.get("enabled").map(|v| v == "on").unwrap_or(true),
        idle: num(&m, "idle").unwrap_or(20).clamp(10, 600),
        max: num(&m, "max").unwrap_or(1500).clamp(30, 1500),
        max_heat: num(&m, "max_heat").unwrap_or(MAX_SLEEP_HEATING).clamp(60, 1500),
        wifi_elp: m.get("wifi_elp").map(|v| v == "on").unwrap_or(false),
        motion: m.get("motion").map(|v| v != "off").unwrap_or(true),
        motion_far: m.get("motion").map(|v| v == "on").unwrap_or(false),
        low_batt: m.get("low_batt").and_then(|v| v.parse::<f32>().ok()).unwrap_or(3.60).clamp(0.0, 4.0),
        long_batt: m.get("long_batt").and_then(|v| v.parse::<f32>().ok()).unwrap_or(3.50).clamp(0.0, 4.0),
        trend: m.get("trend").map(|v| v != "off").unwrap_or(true),
        trend_long_batt: m.get("trend_long_batt").and_then(|v| v.parse::<f32>().ok()).unwrap_or(3.70).clamp(0.0, 4.2),
    }
}
fn set_enabled(on: bool) {
    let old = std::fs::read_to_string(SETTINGS).unwrap_or_default();
    let mut out: String = old.lines().filter(|l| !l.trim_start().starts_with("enabled=")).map(|l| format!("{l}\n")).collect();
    out.push_str(&format!("enabled={}\n", if on { "on" } else { "off" }));
    let _ = std::fs::create_dir_all("/var/lib/j49");
    let tmp = format!("{SETTINGS}.tmp");
    if std::fs::write(&tmp, out).is_ok() {
        let _ = std::fs::rename(&tmp, SETTINGS);
    }
}

/// The backplate answers bpd right now (a fresh motion file means frames are coming in).
fn backplate_present() -> bool {
    num(&kv("/run/bpd/pir"), "t").map(|t| unix_now() <= t + 20).unwrap_or(false)
}
fn ssh_sessions() -> usize {
    // dropbear is started per connection by its socket unit ("dropbear -i ..."): every such
    // process is a session. A dropbear that listens by itself (no -i) is not one.
    std::fs::read_dir("/proc")
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                .filter(|e| std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "dropbear").unwrap_or(false))
                .filter(|e| std::fs::read(e.path().join("cmdline")).map(|c| c.split(|b| *b == 0).any(|a| a == b"-i")).unwrap_or(false))
                .count()
        })
        .unwrap_or(0)
}
/// MQTT keep-alive of j49-mqtt when a broker is configured.
fn mqtt_keepalive() -> Option<u64> {
    let m = kv("/var/lib/j49/mqtt.conf");
    m.get("host").filter(|h| !h.is_empty())?;
    Some(num(&m, "keepalive").filter(|k| *k >= 10).unwrap_or(600)) // the default of j49-mqtt
}

// The battery voltage, as j49-mqtt gives it to Home Assistant (the ADC of the power chip). It is
// read in a thread of its own: the read goes over I2C to the power chip, and when that bus is
// stuck (4 December 2026) the read never comes back. j49-sleep then hung and the thermostat
// never slept again, which emptied its battery.
static BATT_MV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static BATT_T: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static BATT_BUSY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn start_battery_probe() {
    use std::sync::atomic::Ordering::Relaxed;
    std::thread::spawn(|| loop {
        BATT_BUSY.store(unix_now(), Relaxed);
        let v = std::fs::read_to_string("/sys/bus/iio/devices/iio:device0/in_voltage0_input").ok().and_then(|s| s.trim().parse::<u64>().ok());
        BATT_BUSY.store(0, Relaxed);
        if let Some(mv) = v {
            BATT_MV.store(mv, Relaxed);
            BATT_T.store(unix_now(), Relaxed);
        }
        std::thread::sleep(Duration::from_secs(20));
    });
}
fn battery_volts() -> Option<f32> {
    use std::sync::atomic::Ordering::Relaxed;
    let t = BATT_T.load(Relaxed);
    (t > 0 && unix_now() <= t + 300).then(|| BATT_MV.load(Relaxed) as f32 * 3.0 / 1000.0).filter(|v| *v > 2.0)
}
/// The read of the power chip has not come back for 10 s: its I2C bus is stuck.
fn i2c_stuck() -> bool {
    let b = BATT_BUSY.load(std::sync::atomic::Ordering::Relaxed);
    b > 0 && unix_now() > b + 10
}
/// Above the start of the saving mode by this much before it ends: no going to and fro.
const SAVE_HYSTERESIS: f32 = 0.10;
/// The battery saving mode: on below low_batt, off again above low_batt + 0.10 V.
///
/// Why (the night of 29 to 30 November 2026, docs/sleep-j49.md): a thermostat that lost a weak
/// access point again and again stayed awake much longer (three minutes without a network
/// before it sleeps, a new start of the WiFi firmware at every resume). Awake, the backplate
/// cannot keep the battery up: it fell from 3.66 to 3.45 V in two hours and the board started
/// again. In the saving mode it does not wait for a network, and without a network the WiFi
/// is switched off until the battery is back, so no resume starts the chip again.
fn saving(c: &Cfg, was: bool) -> bool {
    if c.low_batt <= 0.0 {
        return false;
    }
    match battery_volts() {
        Some(v) if was => v < c.low_batt + SAVE_HYSTERESIS,
        Some(v) => v < c.low_batt,
        None => was,
    }
}
// ---- the battery trend ----
// Every 10 minutes (while awake and the screen is off, so the screen does not pull the value
// down) the battery voltage goes into /var/lib/j49/battery.hist ("<unix time> <mV at the pin>",
// the last 6 hours; it survives a restart). The trend is the change over the last 4 hours, in
// volts per 4 hours: the mean of the last three values minus that of the first three in the
// window, scaled to 4 hours. Below 0 the battery runs down: the backplate does not keep up.
const HIST: &str = "/var/lib/j49/battery.hist";
const HIST_EVERY: u64 = 600;
const HIST_KEEP: u64 = 6 * 3600;
const TREND_SPAN: u64 = 4 * 3600;
/// Falling ends when the trend is back above this (V per 4 h): no going to and fro.
const TREND_HYSTERESIS: f32 = 0.01;
/// A falling trend counts only below this voltage, and ends at or above TREND_FULL: a full
/// battery on a charger stays at one value, its trend is about 0 and never reaches the
/// hysteresis (seen 6 December 2026: the saving mode stayed on at 3.95 V).
const TREND_BELOW: f32 = 3.80;
const TREND_FULL: f32 = 3.85;
/// Whether the battery runs down: the trend and the voltage of now, and whether it did before.
fn falling_now(trend: Option<f32>, volts: Option<f32>, was: bool) -> bool {
    if volts.map(|v| v >= TREND_FULL).unwrap_or(false) {
        return false;
    }
    match trend {
        Some(t) if was => t < TREND_HYSTERESIS,
        Some(t) => t < 0.0 && volts.map(|v| v < TREND_BELOW).unwrap_or(false),
        None => was,
    }
}
fn hist_load() -> Vec<(u64, u64)> {
    std::fs::read_to_string(HIST)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}
fn hist_save(h: &[(u64, u64)]) {
    let text: String = h.iter().map(|(t, mv)| format!("{t} {mv}\n")).collect();
    let tmp = format!("{HIST}.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, HIST);
    }
}
/// The change of the battery voltage over the last 4 hours, in V per 4 hours; None until there
/// are values over at least 3.5 hours.
fn trend_4h(h: &[(u64, u64)], now: u64) -> Option<f32> {
    let w: Vec<&(u64, u64)> = h.iter().filter(|(t, _)| *t + TREND_SPAN >= now && *t <= now).collect();
    if w.len() < 6 || w[0].0 + TREND_SPAN * 7 / 8 > now {
        return None;
    }
    let mean = |s: &[&(u64, u64)]| (s.iter().map(|p| p.0 as f64).sum::<f64>() / s.len() as f64, s.iter().map(|p| p.1 as f64).sum::<f64>() / s.len() as f64);
    let (t0, v0) = mean(&w[..3]);
    let (t1, v1) = mean(&w[w.len() - 3..]);
    let span = t1 - t0;
    if span < 3600.0 {
        return None;
    }
    Some(((v1 - v0) * 3.0 / 1000.0 * (TREND_SPAN as f64 / span)) as f32)
}
static TREND_MV: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);

/// Above the start of the long sleep by this much before it ends.
const LONG_HYSTERESIS: f32 = 0.15;
/// The long sleep, before the battery is empty: below long_batt (3.50 V) every sleep lasts as
/// long as allowed (max, 1500 s): no shorter sleep for the heating mode (the backplate holds
/// the switch and wakes us when the temperature changes) and none for the MQTT keep-alive (the
/// broker then marks the thermostat offline between wakes; j49-mqtt connects again at each
/// wake). Ends above long_batt + 0.15 V. On the wall a thermostat recharges only while it
/// sleeps: awake it uses more than the backplate gives.
fn long_sleep(c: &Cfg, was: bool) -> bool {
    if c.long_batt <= 0.0 {
        return false;
    }
    match battery_volts() {
        Some(v) if was => v < c.long_batt + LONG_HYSTERESIS,
        Some(v) => v < c.long_batt,
        None => was,
    }
}
/// WiFi off or on for the saving mode (not the owner's switch in the settings: that stays).
fn saving_wifi(on: bool) {
    let run = |a: &[&str]| { let _ = Command::new(a[0]).args(&a[1..]).status(); };
    if on {
        // the same steps as the WiFi switch of the screen (wifi_apply in j49-screen)
        run(&["ip", "link", "set", "wlan0", "up"]);
        run(&["systemctl", "reset-failed", "wpa_supplicant@wlan0"]);
        run(&["systemctl", "restart", "wpa_supplicant@wlan0"]);
        run(&["systemctl", "restart", "systemd-networkd"]);
    } else {
        run(&["systemctl", "stop", "wpa_supplicant@wlan0"]);
        run(&["ip", "link", "set", "wlan0", "down"]);
    }
}

/// Why the head unit must stay awake now (a short key), or None and how long it may sleep.
/// `save`: the battery saving mode (no wait for a network, a shorter time awake after a wake).
fn blocker(c: &Cfg, awake_since: Instant, save: bool) -> Result<u64, &'static str> {
    if !c.enabled {
        return Err("disabled");
    }
    let uptime = std::fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split('.').next().and_then(|v| v.parse::<u64>().ok())).unwrap_or(0);
    if uptime < 120 {
        return Err("boot");
    }
    if awake_since.elapsed() < Duration::from_secs(if save { c.idle.min(10) } else { c.idle }) {
        return Err("just-woke");
    }
    if kv("/run/j49-screen.state").get("asleep").map(|v| v != "1").unwrap_or(true) {
        return Err("screen-on");
    }
    let mut secs = c.max;
    let heat = kv("/run/bpd/heat");
    match num(&heat, "t") {
        Some(t) if unix_now() <= t + 30 => {
            // About to switch (the waiting time before a start runs): stay for that. With the
            // heat simply on we may sleep: the backplate holds the switch and wakes us when
            // the temperature changes; when we never come back, its watchdog switches the heat
            // off after the quiet time plus 30 minutes (docs/backplate-heatlink-flow.md).
            // (no relay state at all: no backplate, nothing is pending)
            let pending = matches!((num(&heat, "demand"), num(&heat, "relay")), (Some(d), Some(r)) if d != r);
            if num(&heat, "wait").unwrap_or(0) > 0 || pending {
                return Err("heat");
            }
            if heat.get("mode").map(|m| m == "heat").unwrap_or(false) {
                secs = secs.min(c.max_heat);
            }
        }
        // bpd is not running or stuck: do not sleep on top of that
        _ => return Err("bpd"),
    }
    if ssh_sessions() > 0 {
        return Err("ssh");
    }
    // j49-update writes the flash memory, or looks whether a new system works: a sleep in the
    // middle of that breaks the download, or restarts the WiFi chip it is waiting for
    if kv("/run/j49-update.state").contains_key("busy") {
        return Err("update");
    }
    if std::path::Path::new("/run/j49-web/pending").exists() {
        return Err("login");
    }
    if age("/run/j49-web/last").map(|a| a < 60).unwrap_or(false) {
        return Err("web");
    }
    // WiFi is wanted but not connected yet (after a boot the access point takes a minute or
    // two): wait for it. Sleeping now would be without wake patterns, the chip would lose the
    // network in every sleep, and the next sleep would start before it is back: the device
    // then is unreachable whenever it sleeps (seen 2026-11-26). After 3 minutes without a
    // network it may sleep anyway; then the network is simply not there.
    // the setup access point is open (j49-wifi): somebody is about to configure WiFi
    if kv("/run/j49-wifi.state").get("mode").map(|m| m == "ap").unwrap_or(false) {
        return Err("wifi-setup");
    }
    let wifi_wanted = num(&kv("/var/lib/j49-screen/settings"), "wifi").unwrap_or(1) != 0;
    // (only within the window of a try: after a boot, and after each new try of the backoff in
    // run(); between tries the head unit sleeps, as the stock software did)
    let _ = (save, awake_since);
    if wifi_wanted && !NET_OK.load(std::sync::atomic::Ordering::Relaxed) && unix_now() < NET_WAIT_UNTIL.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("wifi");
    }
    if let Some(ka) = mqtt_keepalive() {
        // j49-mqtt pings at half the keep-alive and the broker gives up at 1.5 times: sleeping
        // 0.8 of it keeps the connection (0.5 + 0.8 < 1.5)
        secs = secs.min(ka * 8 / 10);
        if secs < 20 {
            return Err("mqtt");
        }
    }
    Ok(secs)
}

fn hexip(ip: &str) -> Option<String> {
    let p: Vec<u8> = ip.split('.').filter_map(|x| x.parse().ok()).collect();
    (p.len() == 4 && ip.split('.').count() == 4).then(|| format!("{:02x}:{:02x}:{:02x}:{:02x}", p[0], p[1], p[2], p[3]))
}
/// The wake patterns for the WiFi chip: (name, pattern in iw's notation). Offsets are bytes of
/// the Ethernet frame; the chip takes no offset, so the 12 address bytes are "not compared".
/// An EAPOL frame: any addresses, ethertype 0x888e.
const KEY_PATTERN: &str = "-:-:-:-:-:-:-:-:-:-:-:-:88:8e";
fn wow_patterns(own_ip: &str, broker: Option<(&str, u16)>) -> Vec<(&'static str, String)> {
    let Some(me) = hexip(own_ip) else { return Vec::new() };
    let head = "-:-:-:-:-:-:-:-:-:-:-:-:08:00:45:-:-:-:-:-:-:-:-:06:-:-"; // IPv4, 20-byte header, TCP
    let mut v = Vec::new();
    if let Some((host, port)) = broker {
        if let Some(b) = hexip(host) {
            v.push(("mqtt", format!("{head}:{b}:{me}:{:02x}:{:02x}", port >> 8, port & 255)));
        }
    }
    v.push(("web", format!("{head}:-:-:-:-:{me}:-:-:00:50")));
    v.push(("ssh", format!("{head}:-:-:-:-:{me}:-:-:00:16")));
    v
}
/// Our address on the network, None while there is no route out (WiFi not connected).
fn own_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}
fn set_wowlan() -> bool {
    let Some(ip) = own_ip() else { return false };
    let m = kv("/var/lib/j49/mqtt.conf");
    let host = m.get("host").cloned().unwrap_or_default();
    let port = num(&m, "port").unwrap_or(1883) as u16;
    let mut pats = wow_patterns(&ip, (!host.is_empty()).then_some((host.as_str(), port)));
    // the owner chooses what may wake the head unit over WiFi: wake=mqtt,web,ssh
    let want = kv("/var/lib/j49/sleep").get("wake").cloned().unwrap_or_else(|| "mqtt,web,ssh".into());
    pats.retain(|(name, _)| want.split(',').any(|w| w.trim() == *name));
    if pats.is_empty() {
        // nothing may wake it, but the chip must stay on the network: a pattern nothing matches
        // (a TCP packet for us to port 0)
        if let Some(me) = hexip(&ip) {
            pats.push(("none", format!("-:-:-:-:-:-:-:-:-:-:-:-:08:00:45:-:-:-:-:-:-:-:-:06:-:-:-:-:-:-:{me}:-:-:00:00")));
        }
    }
    // Always: wake for a key handshake of the access point (EAPOL, ethertype 0x888e). An access
    // point gives a new group key now and then (once a day with common settings) and asks each
    // station to confirm it; one that does not answer within some seconds is thrown off the
    // network. Seen in the log of an access point on 29 November 2026 for two sleeping
    // thermostats at the same moment: "group key handshake failed (RSN) after 4 tries". The
    // thermostat is then off the network until it wakes for something else.
    pats.push(("key", KEY_PATTERN.to_string()));
    // the driver is bound twice at boot, so the phy is not always phy0
    let phy = Command::new("iw").arg("phy").output().ok().and_then(|o| {
        String::from_utf8_lossy(&o.stdout).lines().find_map(|l| l.strip_prefix("Wiphy ").map(|s| s.trim().to_string()))
    });
    let Some(phy) = phy else { return false };
    let mut cmd = Command::new("iw");
    cmd.args(["phy", &phy, "wowlan", "enable", "patterns"]);
    for (_, p) in &pats {
        cmd.arg(p);
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}
/// Name of the interrupt that woke the board, as a short key.
fn wake_reason() -> String {
    let irq = std::fs::read_to_string("/sys/power/pm_wakeup_irq").unwrap_or_default().trim().to_string();
    let line = std::fs::read_to_string("/proc/interrupts")
        .unwrap_or_default()
        .lines()
        .find(|l| l.trim_start().starts_with(&format!("{irq}:")))
        .unwrap_or("")
        .to_string();
    if line.contains("serial:wakeup") || line.contains("49020000.serial") {
        "backplate".into()
    } else if line.contains("gpio") {
        "wifi".into() // the GPIO bank of the WL1271 interrupt; the ring sensor sits on it too
    } else if line.contains("TWL4030") || line.contains("rtc") || line.contains("twl4030") {
        "timer".into()
    } else {
        "unknown".into()
    }
}
fn write_state(state: &str, why: &str, sleeps: u32, last_slept: u64, last_wake: &str, save: bool) {
    let tmp = format!("{STATE}.tmp");
    let long = LONG.load(std::sync::atomic::Ordering::Relaxed);
    let batt = battery_volts().map(|v| format!("{v:.2}")).unwrap_or_default();
    let tr = TREND_MV.load(std::sync::atomic::Ordering::Relaxed);
    let trend = if tr == i64::MIN { String::new() } else { format!("{:.3}", tr as f32 / 1000.0) };
    let (o, lo, ds) = (NET_OUTAGES.load(std::sync::atomic::Ordering::Relaxed), NET_LAST_OUTAGE.load(std::sync::atomic::Ordering::Relaxed), NET_DOWN_SINCE.load(std::sync::atomic::Ordering::Relaxed));
    let down = if ds > 0 { unix_now().saturating_sub(ds) } else { 0 };
    let net_ok = NET_OK.load(std::sync::atomic::Ordering::Relaxed) as u8;
    if std::fs::write(&tmp, format!("state={state}\nwhy={why}\nsleeps={sleeps}\nlast_slept={last_slept}\nlast_wake={last_wake}\nsaving={}\nlong={}\nbattery={batt}\ntrend={trend}\ni2c_stuck={}\nnet_ok={net_ok}\nnet_outages={o}\nnet_last_outage={lo}\nnet_down={down}\nt={}\n", save as u8, long as u8, i2c_stuck() as u8, unix_now())).is_ok() {
        let _ = std::fs::rename(&tmp, STATE);
    }
}

/// One sleep. Returns (seconds asleep, what woke us), or None when it was called off.
/// Keep the WiFi chip out of its deepest sleep state (ELP) while the head unit is suspended.
/// With ELP the chip did not answer the driver's wake-up at nearly every resume ("ELP wakeup
/// timeout"), and the driver then restarted it and joined the network again; kept in its
/// lighter power-save state it came back clean (5 of 5 on 28 November 2026, also when a packet
/// woke the head unit). The driver's debugfs has the switch: 1 = power save without ELP,
/// 2 = with. `wifi_elp=on` in the settings leaves ELP on.
fn wifi_no_elp(c: &Cfg) {
    if c.wifi_elp {
        return;
    }
    if let Ok(dir) = std::fs::read_dir("/sys/kernel/debug/ieee80211") {
        for e in dir.flatten() {
            let f = e.path().join("wlcore/sleep_auth");
            if std::fs::read_to_string(&f).map(|v| v.trim() != "1").unwrap_or(false) {
                let _ = std::fs::write(&f, "1");
            }
        }
    }
}

fn sleep_once(c: &Cfg, secs: u64) -> Option<(u64, String)> {
    wifi_no_elp(c);
    let wow = set_wowlan();
    let _ = std::fs::write(TTY_WAKE, "enabled");
    let backplate = backplate_present();
    if backplate {
        let mut mask = WAKE_TIMER | WAKE_TEMPERATURE;
        if c.motion {
            mask |= WAKE_NEAR_PIR | if c.motion_far { WAKE_PIR } else { 0 };
        }
        let _ = std::fs::remove_file("/run/bpd/quiet-end");
        let _ = std::fs::write("/run/bpd/quiet-request", format!("{secs} {mask:04x}\n"));
        // bpd picks the request up within a second and marks the quiet mode with a file
        let t0 = Instant::now();
        while !std::path::Path::new("/run/bpd/quiet").exists() {
            if t0.elapsed() > Duration::from_secs(4) {
                let _ = std::fs::remove_file("/run/bpd/quiet-request");
                let _ = std::fs::write("/run/bpd/quiet-end", "");
                println!("sleep called off: bpd did not put the backplate in quiet mode");
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // Frames the backplate had already started still arrive for about a second, and each
        // of them would wake us again at once (seen: a "sleep" of 1 s). Let them pass first.
        std::thread::sleep(Duration::from_millis(1500));
    }
    // the RTC alarm: the only timer without a backplate, the safety net with one
    let _ = std::fs::write(RTC_ALARM, "0");
    let _ = std::fs::write(RTC_ALARM, format!("+{}", secs + if backplate { 20 } else { 0 }));
    let _ = Command::new("sync").status();
    println!("sleeping for at most {secs} s (backplate {}, wake-on-WLAN {})", if backplate { "quiet" } else { "absent" }, if wow { "set" } else { "NOT set" });
    let temp0 = kv("/run/bpd/sht20").get("temp").cloned().unwrap_or_default();
    let before = unix_now();
    // the write returns after the wake; it reports an error although the board slept, because
    // two power domains do not reach their target state (docs/sleep-j49.md)
    let _ = std::fs::write("/sys/power/state", "mem");
    let slept = unix_now().saturating_sub(before);
    let mut reason = wake_reason();
    let mut detail = String::new();
    // A wake over WiFi: by the broker, the web page or SSH? The chip does not say which pattern
    // it was; what happens in the first seconds does. The ring sits on the same interrupt line.
    if reason == "wifi" {
        let t0 = unix_now();
        for _ in 0..8 {
            let fresh = |path: &str| num(&kv(path), "t").map(|t| t + 1 >= t0).unwrap_or(false);
            if ssh_sessions() > 0 {
                reason = "ssh".into();
            } else if age("/run/j49-web/last").map(|a| a < 6).unwrap_or(false) {
                reason = "web".into();
            } else if fresh("/run/j49-mqtt.rx") {
                reason = "mqtt".into();
            } else if kv("/run/j49-screen.state").get("asleep").map(|v| v != "1").unwrap_or(false) {
                reason = "ring".into();
            }
            if reason != "wifi" {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    // the backplate's call when the time we asked for is over is its timer, not an event
    if reason == "backplate" && slept + 3 >= secs {
        reason = "timer".into();
    }
    let _ = std::fs::write(RTC_ALARM, "0");
    if backplate {
        let _ = std::fs::write("/run/bpd/quiet-end", ""); // bpd talks again, the backplate streams
    }
    // A wake by the backplate before the time was up: for the temperature, or for movement? Its
    // call does not say; what it sends in the first seconds after it does.
    if reason == "backplate" && slept + 3 < secs {
        std::thread::sleep(Duration::from_secs(3));
        let temp1 = kv("/run/bpd/sht20").get("temp").cloned().unwrap_or_default();
        let moved = num(&kv("/run/bpd/pir"), "motion_t").map(|t| t + 5 >= unix_now()).unwrap_or(false);
        detail = format!(" ({}{})", if moved { "movement" } else { "no movement" }, if temp0 != temp1 { format!(", temperature {temp0} -> {temp1}") } else { ", temperature the same".into() });
    }
    println!("awake after {slept} s, woken by {reason}{detail}");
    // Seen on 27/28 November 2026: after some resumes the I2C bus of the power chip (TWL4030) is
    // stuck ("timeout waiting for bus ready"). Every later resume then fails for the regulators
    // and the WiFi card, and the thermostat stays unreachable for hours. The clock sits on that
    // bus: when it cannot be read any more, only a restart helps. Better one minute of restart
    // than hours without a network.
    if std::path::Path::new("/sys/class/rtc/rtc0").exists() && std::fs::read_to_string("/sys/class/rtc/rtc0/since_epoch").is_err() {
        std::thread::sleep(Duration::from_secs(2));
        if std::fs::read_to_string("/sys/class/rtc/rtc0/since_epoch").is_err() {
            println!("the power chip does not answer after this resume (I2C bus stuck): restarting");
            let _ = std::fs::write("/var/lib/j49/last-i2c-restart", format!("t={}\n", unix_now()));
            let _ = std::process::Command::new("systemctl").args(["reboot", "--force"]).status();
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    Some((slept, reason))
}

static LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Until this unix time the head unit stays awake to wait for the network (blocker).
static NET_WAIT_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// A lost network, as the stock software handles it ("network disconnect backoff" in nlclient):
/// the WiFi stays on, the head unit goes on sleeping, and at a wake after each of these pauses
/// it tries again (wpa_supplicant reassociates) and waits NET_TRY_WAIT seconds for an address.
const NET_BACKOFF: [u64; 5] = [60, 120, 300, 600, 1200];
const NET_TRY_WAIT: u64 = 45;
/// The WiFi goes off only with a low battery (stock: "turning off wi-fi due to low battery"),
/// not because the network is gone; on again from WIFI_ON_BATT.
const WIFI_OFF_BATT: f32 = 3.45;
const WIFI_ON_BATT: f32 = 3.60;
static NET_OUTAGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NET_LAST_OUTAGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NET_DOWN_SINCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The link works: an address on wlan0 and the router answers ARP (arp.rs). Checked once after
/// each wake and every minute while awake.
static NET_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn backoff_after(tries: u32) -> u64 {
    NET_BACKOFF[(tries.max(1) as usize - 1).min(NET_BACKOFF.len() - 1)]
}

fn run() {
    start_battery_probe();
    let mut awake_since = Instant::now();
    let (mut sleeps, mut last_slept, mut last_wake) = (0u32, 0u64, String::new());
    let mut last_why = "";
    let mut save = false; // the battery saving mode
    let mut wifi_off = false; // switched off for a low battery
    // a lost network: since when, how many tries, when the next one
    let (mut net_tries, mut net_next) = (0u32, 0u64);
    // the last check of the router: for which wake, when, and its answer
    let (mut checked_wake, mut checked_at, mut router_ok) = (None::<Instant>, Instant::now(), true);
    // after a boot the access point takes a minute or two: wait for it at most 3 minutes
    NET_WAIT_UNTIL.store(unix_now() + 180, std::sync::atomic::Ordering::Relaxed);
    let mut hist = hist_load();
    let mut falling = false; // the battery trend is below 0
    let mut by_level = false; // the long sleep because of the voltage alone
    loop {
        let c = read_cfg();
        // a value for the history every 10 minutes, fresh and with the screen off
        let now_t = unix_now();
        let bt = BATT_T.load(std::sync::atomic::Ordering::Relaxed);
        let screen_off = kv("/run/j49-screen.state").get("asleep").map(|v| v == "1").unwrap_or(false);
        if bt + 30 >= now_t && screen_off && hist.last().map(|(t, _)| now_t >= t + HIST_EVERY).unwrap_or(true) {
            hist.push((now_t, BATT_MV.load(std::sync::atomic::Ordering::Relaxed)));
            hist.retain(|(t, _)| *t + HIST_KEEP >= now_t && *t <= now_t);
            hist_save(&hist);
        }
        let trend = trend_4h(&hist, now_t);
        TREND_MV.store(trend.map(|v| (v * 1000.0).round() as i64).unwrap_or(i64::MIN), std::sync::atomic::Ordering::Relaxed);
        let fall = c.trend && falling_now(trend, battery_volts(), falling);
        if fall != falling {
            let tv = trend.map(|v| format!("{v:+.3} V per 4 h")).unwrap_or_else(|| "?".into());
            println!("{}", if fall { format!("battery trend {tv}: falling, saving mode on") } else { format!("battery trend {tv}: no longer falling") });
            falling = fall;
        }
        let was_long = LONG.load(std::sync::atomic::Ordering::Relaxed);
        let level = long_sleep(&c, was_long && by_level);
        // falling and low: the long sleep too
        let low = battery_volts().map(|v| v < c.trend_long_batt).unwrap_or(false);
        let long = level || (falling && low);
        by_level = level;
        if long != was_long {
            let v = battery_volts().map(|v| format!("{v:.2} V")).unwrap_or_else(|| "?".into());
            println!("{}", if long && !level { format!("battery {v}: long sleep on (falling, below {:.2} V)", c.trend_long_batt) } else if long { format!("battery {v}: long sleep on (below {:.2} V)", c.long_batt) } else { format!("battery {v}: long sleep off") });
            LONG.store(long, std::sync::atomic::Ordering::Relaxed);
        }
        let now = saving(&c, save) || long || falling;
        if now != save {
            let v = battery_volts().map(|v| format!("{v:.2} V")).unwrap_or_else(|| "?".into());
            println!("{}", if now && long { format!("battery {v}: saving mode on (with the long sleep)") } else if now && falling { format!("battery {v}: saving mode on (the trend falls)") } else if now { format!("battery {v}: saving mode on (below {:.2} V)", c.low_batt) } else { format!("battery {v}: saving mode off") });
            save = now;
        }
        // The WiFi goes off only with a low battery, whatever the network does (a lost network
        // used to switch it off in the saving mode: thermostat B stayed off the network for good
        // on 9 December), and on again when the battery is back.
        let wifi_wanted = num(&kv("/var/lib/j49-screen/settings"), "wifi").unwrap_or(1) != 0;
        let volts = battery_volts();
        // (never while j49-update downloads or writes: that would break the update off, as on
        // 9 December)
        let updating = kv("/run/j49-update.state").contains_key("busy");
        if !wifi_off && wifi_wanted && !updating && volts.map(|v| v < WIFI_OFF_BATT).unwrap_or(false) {
            println!("battery {:.2} V: WiFi off until the battery is back ({WIFI_ON_BATT:.2} V)", volts.unwrap_or(0.0));
            saving_wifi(false);
            wifi_off = true;
        }
        // On again only when the last three values of the history (every 10 minutes, screen off)
        // are all at WIFI_ON_BATT: one value read just after a long sleep is higher than the
        // battery holds awake (3.60 V at a wake, 3.51 V a minute later on 10 December), and the
        // WiFi went on and off again.
        let rested = hist.len() >= 3 && hist[hist.len() - 3..].iter().all(|(_, mv)| *mv as f32 * 3.0 / 1000.0 >= WIFI_ON_BATT);
        if wifi_off && (rested || !wifi_wanted) {
            if wifi_wanted {
                println!("WiFi on again");
                saving_wifi(true);
                NET_WAIT_UNTIL.store(unix_now() + 180, std::sync::atomic::Ordering::Relaxed);
            }
            wifi_off = false;
        }
        // a lost network: keep the WiFi on, sleep, try again with growing pauses
        if wifi_wanted && !wifi_off {
            use std::sync::atomic::Ordering::Relaxed;
            let now = unix_now();
            // an address alone is no link: ask the router (once per wake, and every minute)
            let ip = own_ip();
            if let Some(a) = ip.as_deref().and_then(|s| s.parse::<std::net::Ipv4Addr>().ok()) {
                // (every 10 s while a try waits for the link, else every minute)
                let every = if !router_ok && now < NET_WAIT_UNTIL.load(Relaxed) { 10 } else { 60 };
                if checked_wake != Some(awake_since) || checked_at.elapsed() >= Duration::from_secs(every) {
                    let ok = arp::gateway_answers(a, Duration::from_secs(2)).unwrap_or(true);
                    if !ok && router_ok {
                        println!("the router does not answer ARP: the link is gone although wlan0 has an address");
                    }
                    router_ok = ok;
                    checked_wake = Some(awake_since);
                    checked_at = Instant::now();
                }
            }
            let ok = ip.is_some() && router_ok;
            NET_OK.store(ok, Relaxed);
            if ok {
                let since = NET_DOWN_SINCE.swap(0, Relaxed);
                if since > 0 {
                    let secs = now.saturating_sub(since);
                    NET_OUTAGES.fetch_add(1, Relaxed);
                    NET_LAST_OUTAGE.store(secs, Relaxed);
                    println!("network back after {secs} s ({net_tries} tries)");
                }
                net_tries = 0;
            } else if now >= NET_WAIT_UNTIL.load(Relaxed) {
                if NET_DOWN_SINCE.load(Relaxed) == 0 {
                    NET_DOWN_SINCE.store(now, Relaxed);
                    net_next = now + backoff_after(1);
                    println!("no network: sleeping on, the next try in {} s", backoff_after(1));
                } else if now >= net_next {
                    net_tries += 1;
                    let _ = Command::new("wpa_cli").args(["-i", "wlan0", "reassociate"]).status();
                    NET_WAIT_UNTIL.store(now + NET_TRY_WAIT, Relaxed);
                    net_next = now + NET_TRY_WAIT + backoff_after(net_tries + 1);
                    println!("no network for {} s: try {net_tries}, the next in {} s", now.saturating_sub(NET_DOWN_SINCE.load(Relaxed)), backoff_after(net_tries + 1));
                }
            }
        }
        match blocker(&c, awake_since, save) {
            Err(why) => {
                if why != last_why && c.enabled {
                    println!("awake: {why}");
                }
                last_why = why;
                write_state("awake", why, sleeps, last_slept, &last_wake, save);
                std::thread::sleep(Duration::from_secs(2));
            }
            Ok(secs) => {
                last_why = "";
                write_state("asleep", "", sleeps, last_slept, &last_wake, save);
                // j49-mqtt looks at this file every 2 s: give it the time to tell the broker that
                // the device goes to sleep, or Home Assistant would never show it
                if mqtt_keepalive().is_some() {
                    std::thread::sleep(Duration::from_millis(2600));
                    if blocker(&c, awake_since, save).is_err() {
                        continue; // something came up in the meantime
                    }
                }
                // the long sleep: as long as allowed, whatever shortened it (heat mode, MQTT)
                let secs = if long { secs.max(c.max) } else { secs };
                if let Some((slept, reason)) = sleep_once(&c, secs) {
                    sleeps += 1;
                    last_slept = slept;
                    last_wake = reason;
                }
                awake_since = Instant::now();
                write_state("awake", "just-woke", sleeps, last_slept, &last_wake, save);
            }
        }
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("run") => run(),
        Some("on") => {
            set_enabled(true);
            println!("sleeping allowed");
        }
        Some("off") => {
            set_enabled(false);
            println!("sleeping off: the device stays awake");
        }
        Some("status") => {
            let c = read_cfg();
            println!("enabled={} idle={} max={} motion={}", if c.enabled { "on" } else { "off" }, c.idle, c.max, if !c.motion { "off" } else if c.motion_far { "on" } else { "near" });
            print!("{}", std::fs::read_to_string(STATE).unwrap_or_else(|_| "the service is not running\n".into()));
        }
        _ => {
            eprintln!("usage: j49-sleep run|on|off|status");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patterns() {
        let p = wow_patterns("192.168.1.50", Some(("192.168.1.10", 1883)));
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], ("mqtt", "-:-:-:-:-:-:-:-:-:-:-:-:08:00:45:-:-:-:-:-:-:-:-:06:-:-:c0:a8:01:0a:c0:a8:01:32:07:5b".to_string()));
        assert!(p[1].1.ends_with(":-:-:-:-:c0:a8:01:32:-:-:00:50"));
        assert!(p[2].1.ends_with(":-:-:-:-:c0:a8:01:32:-:-:00:16"));
        // 12 address bytes + type + IP header up to the ports: destination port at bytes 36-37
        assert_eq!(p[2].1.split(':').count(), 38);
        assert_eq!(p[0].1.split(':').count(), 36);
        // a broker given by name gets no pattern; no address, no patterns at all
        assert_eq!(wow_patterns("192.168.1.50", Some(("broker.local", 1883))).len(), 2);
        assert!(wow_patterns("", None).is_empty());
        assert_eq!(hexip("1.2.3"), None);
    }
    #[test]
    fn settings() {
        let m = kv_text("enabled=on\nidle=5   # too short\nmax=99999\nmotion=off\n");
        assert_eq!(m.get("enabled").map(|s| s.as_str()), Some("on"));
        assert_eq!(num(&m, "idle"), Some(5));
        assert_eq!(num(&m, "max"), Some(99999));
    }
    #[test]
    fn saving_mode_has_a_margin() {
        // the decision without a battery reading keeps what it was
        let c = Cfg { enabled: true, idle: 20, max: 1500, max_heat: 300, wifi_elp: false, motion: true, motion_far: false, low_batt: 0.0, long_batt: 0.0, trend: true, trend_long_batt: 3.70 };
        assert!(!saving(&c, true)); // 0 = never
        let on = |v: f32, was: bool, low: f32| if was { v < low + SAVE_HYSTERESIS } else { v < low };
        assert!(on(3.55, false, 3.60));
        assert!(!on(3.65, false, 3.60));
        assert!(on(3.65, true, 3.60)); // stays on until 3.70
        assert!(!on(3.71, true, 3.60));
    }
    #[test]
    fn long_sleep_has_a_margin() {
        use std::sync::atomic::Ordering::Relaxed;
        let c = Cfg { enabled: true, idle: 20, max: 1500, max_heat: 300, wifi_elp: false, motion: true, motion_far: false, low_batt: 3.60, long_batt: 3.50, trend: true, trend_long_batt: 3.70 };
        let set = |v: f32| { BATT_MV.store((v * 1000.0 / 3.0) as u64, Relaxed); BATT_T.store(unix_now(), Relaxed); };
        set(3.45);
        assert!(long_sleep(&c, false));
        set(3.60);
        assert!(long_sleep(&c, true)); // stays on until 3.65
        assert!(!long_sleep(&c, false));
        set(3.70);
        assert!(!long_sleep(&c, true));
        BATT_T.store(0, Relaxed); // no value: stays as it was
        assert!(long_sleep(&c, true));
        assert!(!long_sleep(&c, false));
    }
    #[test]
    fn trend_over_4_hours() {
        let now = 100_000u64;
        // 3.80 V falling to 3.70 V over 4 hours, a value every 10 minutes (mV at the pin)
        let h: Vec<(u64, u64)> = (0..=24).map(|k| (now - 4 * 3600 + k * 600, ((3.80 - 0.10 * k as f64 / 24.0) * 1000.0 / 3.0) as u64)).collect();
        let t = trend_4h(&h, now).unwrap();
        assert!((t + 0.10).abs() < 0.02, "{t}");
        // only 2 hours of values: no trend yet
        let short: Vec<(u64, u64)> = h.iter().copied().filter(|(t, _)| *t + 2 * 3600 >= now).collect();
        assert!(trend_4h(&short, now).is_none());
        // rising
        let up: Vec<(u64, u64)> = h.iter().rev().enumerate().map(|(k, (_, mv))| (now - 4 * 3600 + k as u64 * 600, *mv)).collect();
        assert!(trend_4h(&up, now).unwrap() > 0.05);
    }
    #[test]
    fn falling_needs_a_low_battery() {
        // falling and low: on; falling but high: off; on until the trend rises or it is full
        assert!(falling_now(Some(-0.1), Some(3.70), false));
        assert!(!falling_now(Some(-0.1), Some(3.82), false));
        assert!(falling_now(Some(0.0), Some(3.82), true));
        assert!(!falling_now(Some(0.0), Some(3.95), true)); // full on a charger
        assert!(!falling_now(Some(0.02), Some(3.75), true));
        assert!(falling_now(None, Some(3.70), true));
    }
    #[test]
    fn network_backoff_grows() {
        assert_eq!(backoff_after(0), 60);
        assert_eq!(backoff_after(1), 60);
        assert_eq!(backoff_after(2), 120);
        assert_eq!(backoff_after(4), 600);
        assert_eq!(backoff_after(9), 1200);
    }
}

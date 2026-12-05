// The buses of the J49 as diagnostics: I2C, UART (the backplate) and SPI, for Home Assistant
// (diagnostics=on in /var/lib/j49/mqtt.conf; docs/home-assistant.md, "Diagnostics of the buses").
//
// I2C 0 (48070000) is the power chip (TWL4030: battery ADC, interrupts, regulators), I2C 1
// (48072000) the ring sensor (adbs-a330), I2C 2 (48060000) the backlight driver (lm3530).
// UART 2 (ttyS2) goes to the backplate; SPI 0 drives the panel, SPI 1 the Thread radio.
//
// On 4 December 2026 I2C 0 got stuck on a thermostat: every read of the power chip hung, and
// every program that read the battery hung with it (j49-mqtt too). So the battery is read here
// in a thread of its own; when that read does not come back, the bus is reported as stuck and
// the rest of j49-mqtt goes on.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const BATTERY: &str = "/sys/bus/iio/devices/iio:device0/in_voltage0_input";
/// errors per I2C bus seen in the kernel log since the start: (count, unix time of the last)
static I2C_ERR: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static I2C_LAST: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static SPI_ERR_LOG: AtomicU64 = AtomicU64::new(0);
/// the battery probe: the last value (mV at the pin), when it came, when the read began (0 =
/// no read going on)
static BATT_MV: AtomicU64 = AtomicU64::new(0);
static BATT_T: AtomicU64 = AtomicU64::new(0);
static PROBE_BUSY_SINCE: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Which I2C bus a kernel message is about, if it reports an error on one.
pub fn i2c_bus_of(msg: &str) -> Option<usize> {
    let m = msg.to_ascii_lowercase();
    let bad = ["error", "fail", "timeout", "timed out", "nack", "arbitration", "busy"].iter().any(|w| m.contains(w));
    if !bad {
        return None;
    }
    if m.contains("48070000.i2c") || m.starts_with("twl") || m.contains(" twl") {
        Some(0)
    } else if m.contains("48072000.i2c") || m.contains("adbs-a330") {
        Some(1)
    } else if m.contains("48060000.i2c") || m.contains("lm3530") {
        Some(2)
    } else {
        None
    }
}

/// Start the threads: the kernel log reader and the battery probe. Once per program.
pub fn start() {
    std::thread::spawn(|| {
        use std::io::Read;
        // /dev/kmsg gives one record per read: "prio,seq,time,flags;message"; first the records
        // still in the buffer, then each new one
        let Ok(mut f) = std::fs::File::open("/dev/kmsg") else { return };
        let mut buf = vec![0u8; 8192];
        loop {
            match f.read(&mut buf) {
                Ok(0) => std::thread::sleep(Duration::from_secs(1)),
                Ok(n) => {
                    let rec = String::from_utf8_lossy(&buf[..n]);
                    let msg = rec.split_once(';').map(|(_, m)| m).unwrap_or(&rec);
                    let msg = msg.lines().next().unwrap_or("");
                    if let Some(b) = i2c_bus_of(msg) {
                        I2C_ERR[b].fetch_add(1, Ordering::Relaxed);
                        I2C_LAST[b].store(now(), Ordering::Relaxed);
                    } else if msg.contains("spi") && ["error", "fail", "timeout", "timed out"].iter().any(|w| msg.to_ascii_lowercase().contains(w)) {
                        SPI_ERR_LOG.fetch_add(1, Ordering::Relaxed);
                    }
                }
                // EPIPE: records were overwritten before we read them; go on
                Err(e) if e.raw_os_error() == Some(libc_epipe()) => {}
                Err(_) => std::thread::sleep(Duration::from_secs(5)),
            }
        }
    });
    std::thread::spawn(|| loop {
        PROBE_BUSY_SINCE.store(now(), Ordering::Relaxed);
        // this read goes over I2C 0; when the bus is stuck it does not come back (the thread
        // hangs, the program does not)
        let v = std::fs::read_to_string(BATTERY).ok().and_then(|s| s.trim().parse::<u64>().ok());
        PROBE_BUSY_SINCE.store(0, Ordering::Relaxed);
        if let Some(mv) = v {
            BATT_MV.store(mv, Ordering::Relaxed);
            BATT_T.store(now(), Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_secs(30));
    });
}
fn libc_epipe() -> i32 {
    32
}

/// The battery voltage (V), if a read of the last 5 minutes gave one.
pub fn battery_volts() -> Option<f32> {
    let t = BATT_T.load(Ordering::Relaxed);
    (t > 0 && now() <= t + 300).then(|| BATT_MV.load(Ordering::Relaxed) as f32 * 3.0 / 1000.0)
}

/// ok, stuck (a read of the power chip has not come back for 10 s) or unknown (no read yet).
pub fn i2c0_state() -> &'static str {
    let busy = PROBE_BUSY_SINCE.load(Ordering::Relaxed);
    if busy > 0 && now() > busy + 10 {
        "stuck"
    } else if BATT_T.load(Ordering::Relaxed) > 0 {
        "ok"
    } else {
        "unknown"
    }
}

/// The counters of one UART from /proc/tty/driver/serial: (tx, rx, errors = fe + pe + oe + brk).
pub fn uart_counts(text: &str, port: u32) -> Option<(u64, u64, u64)> {
    let line = text.lines().find(|l| l.trim_start().starts_with(&format!("{port}:")))?;
    let get = |k: &str| line.split_whitespace().find_map(|w| w.strip_prefix(k).and_then(|v| v.parse::<u64>().ok())).unwrap_or(0);
    Some((get("tx:"), get("rx:"), get("fe:") + get("pe:") + get("oe:") + get("brk:")))
}

/// The topics (relative to the prefix) with their values. The names are fixed: the discovery
/// (sensors()) announces the same ones.
pub fn values() -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = Vec::new();
    v.push(("diag/i2c0/state", i2c0_state().to_string()));
    for (b, k) in ["diag/i2c0/errors", "diag/i2c1/errors", "diag/i2c2/errors"].iter().enumerate() {
        v.push((k, I2C_ERR[b].load(Ordering::Relaxed).to_string()));
    }
    let serial = std::fs::read_to_string("/proc/tty/driver/serial").unwrap_or_default();
    if let Some((tx, rx, err)) = uart_counts(&serial, 2) {
        v.push(("diag/uart2/tx", tx.to_string()));
        v.push(("diag/uart2/rx", rx.to_string()));
        v.push(("diag/uart2/errors", err.to_string()));
    }
    // the link with the backplate as bpd sees it
    let link = std::fs::read_to_string("/run/bpd/link").unwrap_or_default();
    let lk = |k: &str| link.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('='))).map(|s| s.trim().to_string());
    v.push(("diag/backplate/handshakes", lk("handshakes").unwrap_or_else(|| "0".into())));
    v.push(("diag/backplate/session_errors", lk("session_errors").unwrap_or_else(|| "0".into())));
    // seconds since bpd last wrote what the backplate measured
    let heat = std::fs::read_to_string("/run/bpd/heat").unwrap_or_default();
    if let Some(t) = heat.lines().find_map(|l| l.strip_prefix("t=")).and_then(|s| s.trim().parse::<u64>().ok()) {
        v.push(("diag/backplate/age", now().saturating_sub(t).to_string()));
    }
    for (m, keys) in [(0, ["diag/spi0/messages", "diag/spi0/errors", "diag/spi0/timedout"]), (1, ["diag/spi1/messages", "diag/spi1/errors", "diag/spi1/timedout"])] {
        for (k, f) in keys.iter().zip(["messages", "errors", "timedout"]) {
            if let Ok(s) = std::fs::read_to_string(format!("/sys/class/spi_master/spi{m}/statistics/{f}")) {
                let n = s.trim().parse::<u64>().unwrap_or(0);
                v.push((k, n.to_string()));
            }
        }
    }
    v.push(("diag/spi/log_errors", SPI_ERR_LOG.load(Ordering::Relaxed).to_string()));
    v
}

/// The sensors to announce: (object id, topic, name key in the language file, unit, counter).
pub const SENSORS: [(&str, &str, &str, &str, bool); 17] = [
    ("diag_i2c0_state", "diag/i2c0/state", "diag.i2c0_state", "", false),
    ("diag_i2c0_errors", "diag/i2c0/errors", "diag.i2c0_errors", "", true),
    ("diag_i2c1_errors", "diag/i2c1/errors", "diag.i2c1_errors", "", true),
    ("diag_i2c2_errors", "diag/i2c2/errors", "diag.i2c2_errors", "", true),
    ("diag_uart2_tx", "diag/uart2/tx", "diag.uart2_tx", "B", true),
    ("diag_uart2_rx", "diag/uart2/rx", "diag.uart2_rx", "B", true),
    ("diag_uart2_errors", "diag/uart2/errors", "diag.uart2_errors", "", true),
    ("diag_bp_handshakes", "diag/backplate/handshakes", "diag.bp_handshakes", "", true),
    ("diag_bp_session_errors", "diag/backplate/session_errors", "diag.bp_session_errors", "", true),
    ("diag_bp_age", "diag/backplate/age", "diag.bp_age", "s", false),
    ("diag_spi0_messages", "diag/spi0/messages", "diag.spi0_messages", "", true),
    ("diag_spi0_errors", "diag/spi0/errors", "diag.spi0_errors", "", true),
    ("diag_spi0_timedout", "diag/spi0/timedout", "diag.spi0_timedout", "", true),
    ("diag_spi1_messages", "diag/spi1/messages", "diag.spi1_messages", "", true),
    ("diag_spi1_errors", "diag/spi1/errors", "diag.spi1_errors", "", true),
    ("diag_spi1_timedout", "diag/spi1/timedout", "diag.spi1_timedout", "", true),
    ("diag_spi_log_errors", "diag/spi/log_errors", "diag.spi_log_errors", "", true),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buses() {
        assert_eq!(i2c_bus_of("omap_i2c 48070000.i2c: timeout waiting for bus ready"), Some(0));
        assert_eq!(i2c_bus_of("twl: Read failed (mod 1, reg 0x01 count 1)"), Some(0));
        assert_eq!(i2c_bus_of("twl4030: I2C error -16 reading PIH ISR"), Some(0));
        assert_eq!(i2c_bus_of("lm3530 2-0036: i2c write failed"), Some(2));
        assert_eq!(i2c_bus_of("adbs-a330 1-0057: read error -121"), Some(1));
        assert_eq!(i2c_bus_of("omap_i2c 48070000.i2c: bus 0 rev4.4 at 2600 kHz"), None);
        assert_eq!(i2c_bus_of("twl4030_madc: probed"), None);
    }
    #[test]
    fn uart() {
        let t = "serinfo:1.0 driver revision:\n2: uart:8250 mmio:0x49020000 irq:90 tx:2469 rx:34105 brk:4 RTS|CTS\n";
        assert_eq!(uart_counts(t, 2), Some((2469, 34105, 4)));
        assert_eq!(uart_counts(t, 3), None);
    }
}

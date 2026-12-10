# Sleep on our own system: what works (J49, kernel 6.6.64)

> **State on 29 November 2026: with the WiFi chip kept out of ELP (the last point below) one
> thermostat on a real backplate kept its battery level for 24 hours, a night included**
> (between 3.85 and 3.90 V from 10:00 on 28 November to 10:00 on 29 November, heating a
> house; no loss of WiFi, no restart). Before that fix the battery ran empty within about a
> night. It is one thermostat; a second one and a longer time are still to measure.
> - Measured on 28 November on the thermostat that heats a house, with `j49-sleep` keeping the
>   chip out of ELP since 15:39: battery between 3.85 and 3.92 V from 10:00 to 22:20; from
>   15:00 to 22:20 73 resumes, no "ELP wakeup timeout", no restart of the chip, no stuck I2C
>   bus, no restart of the board. The sleeps were up to 8 minutes long.
> - **Open: after a start of the WiFi chip's firmware, WiFi can stay away for many minutes.**
>   Measured on 29 November 2026 on one thermostat, the interface taken down and up again
>   (which starts the firmware anew), time until it was on the network with an address:
>   5, 10, 15, 28, 43, 129, 135 and 322 s; another start of that day took eighteen minutes.
>   What the log shows: an authentication is three frames within about 0.1 s, and often none
>   is acknowledged ("authentication with <AP> timed out"). There are good stretches, where
>   the first or second try works, and bad ones of minutes, where every try fails on both
>   access points of the network. wpa_supplicant then leaves the network alone for 10, 20,
>   30, 60, 90, 120 s, which makes the bad stretches longer. Tried and taken out again: a
>   program that takes those waits away (the first runs were 11 to 16 s, but in a bad stretch
>   every try still failed, and asked too often it kept wpa_supplicant from trying at all).
>   The chip's deepest sleep state is not it: it was off in all these runs. While it has no
>   network `j49-sleep` waits three minutes and then sleeps without wake patterns; the
>   driver stops the chip then and boots its firmware at the resume, and it begins anew.
>   Not known: why the frames are not acknowledged, and whether many restarts shortly after
>   each other (as in this measurement) are part of the cause.
> - **Thrown off the network while asleep, by the group key handshake.** In the log of an
>   access point (OpenWrt, hostapd) on 29 November 2026, for two sleeping thermostats at the
>   same moment: "WPA: group key handshake failed (RSN) after 4 tries", then a
>   disconnect. An access point gives a new group key now and then (once a day with common
>   settings) and every station must confirm it within some seconds. Since that day
>   `j49-sleep` always sets a wake pattern for these frames (EAPOL, ethertype 0x888e).
>   **Tried the same day:** with a new group key every two minutes for ten minutes, both
>   thermostats confirmed each of the five within a second ("group key handshake completed").
> - **The night of 29 to 30 November 2026**, both thermostats with release
>   `v2026.11.29-pre3` (the wake pattern for the group key in it). Times in CET; from the logs
>   of the access points and of the thermostats.
>   - Thermostat B (the test unit, on a backplate), on the strong access point (signal -51 dBm): on the network the whole night, no
>     disconnect in the log of the access point, no restart (up for 14.5 hours at 08:30).
>     Asleep 94 % of the time from 06:45 to 08:30 (the part its log still held).
>   - Thermostat A (on the wall, heating the house, installed again that evening), on the weaker access point: "disassociated
>     due to inactivity" at 01:30, 01:38, 03:07 and 03:47, which means the access point got no
>     frame from it for 5 minutes. Back each time after 2 to 3 minutes, except the last: at
>     about 03:50 the thermostat started again. **The cause of that restart is not known**: it
>     was not the restart of `j49-sleep` for a stuck I2C bus (that leaves
>     `/var/lib/j49/last-i2c-restart`, and there is none), and the log of that time is gone.
>     After the restart it joined the strong access point and stayed on it (at least until
>     08:30); asleep 93 % of the time from 06:04 to 08:30.
>   - Battery (Home Assistant, 5-minute means): thermostat B went down to 3.76 V in the evening while
>     it was worked on (restarts, tests, screen awake), was back at 3.90 V by 04:00 and stayed
>     there: asleep, the backplate charges it. Thermostat A was about 3.70 V after its install at
>     22:30 (3.90 V for a few minutes while it hung on a phone over USB), sank slowly to
>     3.66 V by 02:00 and then **fast, to 3.45 V at 03:50: the moment it started again**. After
>     the restart, on the strong access point and asleep, it came back to 3.73 V by 06:00.
>   - Inferred, not proven: the restart of thermostat A was the battery running too low (a brownout).
>     The fast fall from 02:00 is the time it lost the weaker access point again and again;
>     without a network it stays awake longer (three minutes before it sleeps without wake
>     patterns, a new start of the WiFi firmware at every resume), and awake the backplate
>     cannot keep the battery up (seen before, 27 November). So a weak access point can empty
>     the battery within a night.
>   - Open: why thermostat A goes silent on the weaker access point while thermostat B stays on the strong one.
>     Against the battery running empty there is now a saving mode (below 3.60 V; see "The
>     sleep manager"). **The log of a night is lost**: the journal is in memory only and
>     holds about two hours, because every suspend writes a long kernel warning (drm, about
>     70 lines) into it. That warning has to go, or the log has to be kept elsewhere, before a
>     night can be read back.
> - **The night of 30 November to 1 December 2026: thermostat B ran empty, caused by a test.**
>   At 22:19 a screenshot was made on it with `j49-screen --once`. That switched the backlight of
>   the panel on (brightness 120) and left it on, while the running screen program thought the
>   panel was asleep; it switches the backlight off only when the panel goes to sleep. Nobody
>   was in the room to wake the panel, so the backlight burned all night (about 90 mA more):
>   the battery fell from 3.86 V to 3.45 V by 05:00 and then to 2.9 V. At 05:50 `j49-sleep`
>   restarted the board because the I2C bus of the power chip was stuck after a resume
>   (`/var/lib/j49/last-i2c-restart`); with an empty battery it did not come back. The
>   thermostat slept all along. Fixed: `--once` no longer touches the panel or its backlight
>   (seen on a device: backlight 0 before and after). Thermostat A had the same screenshot
>   but people in the room woke its panel, which switched the backlight off again.
> - **A restart of the access point's network throws a sleeping thermostat off**, and it gets
>   back only when it wakes and then has to connect again: after one such restart on
>   29 November 2026 one thermostat was back after 8 minutes, the other after 20. Change the
>   access points in one go, or while the thermostats are awake.
>
> Known so far:
> - After some resumes the I2C bus of the power chip (TWL4030) is stuck ("timeout waiting for
>   bus ready"). Every later resume then fails for the regulators and the WiFi card; the
>   thermostat is unreachable until it restarts. `j49-sleep` restarts the board when it sees
>   this (written, not yet seen at work). What makes the bus stick the first time is not known.
> - Nearly every resume restarts the WiFi chip: "ELP wakeup timeout", then "HW watchdog
>   interrupt received", a firmware reboot and a new association. A patch that skipped the wait
>   in the driver (0009, 28 November) did **not** help: 14 of 16 resumes still failed with it.
>   It was taken out again; the cause is open.
> - The core power domain does not reach its low state in suspend, so a sleep saves less than
>   it should. Stock reaches "off".
> - The chip cannot keep the MQTT connection alive by itself as stock does for its own
>   connection, so the head unit wakes for it.
> - Measured on 28 November on a unit on a charger (no backplate), one suspend by hand each:
>   with wake-on-WLAN armed, 3 of 3 resumes gave "ELP wakeup timeout" and "HW watchdog interrupt
>   received" and a firmware reboot; with wake-on-WLAN disabled the driver stops the chip for the
>   sleep and boots it at the resume without an error, but the new association then ran into
>   "authentication timed out" for many rounds (seconds to minutes). The same timeouts are in the
>   log after every start of the firmware (boot, and for 8 minutes after a kexec).
> - **Found on 28 November: the chip's deepest sleep state (ELP) is what goes wrong.** Five
>   suspends by hand with the chip kept in power save without ELP (`sleep_auth` 1 in the
>   driver's debugfs): no timeout, no restart of the chip, the association stayed, and packets
>   woke the head unit four times. The same run with ELP (`sleep_auth` 2): a timeout and a
>   firmware reboot at the first resume, and the board hung in the next suspend. `j49-sleep` now
>   sets `sleep_auth` 1 before every sleep (`wifi_elp=on` leaves ELP). What the chip uses more
>   in that state is not measured yet. Why ELP fails on this board is not known.
> - Stock uses another firmware for the chip (`wl127x-fw-4-*.bin`, "FRev 4.0.0.0.4"), with the
>   TCP keep-alive in the chip; mainline has `wl127x-fw-5-sr.bin` (6.3.10.0.142).
> The rest of this document is the record of how it was built and what was measured.

How stock does it is in `sleep-stock.md`. This file records what was tried on our system.
"Observed" = seen on the device; "inferred" = concluded from that; "unknown" = not established.

## State

Until 26 November 2026 the head unit did not suspend in normal use. Since 27 November 2026 it
does: `j49-sleep` (below) is on unless it is switched off, and since 28 November it also sleeps
while the heat is on. The note at the top says how well that works.

The panel sleeps apart from that (backlight off after 25 s); `j49-screen` reports it as
`asleep=` and `j49-mqtt` as the topic `screen`.

## Suspend to RAM, tests of 2026-11-26 on the test backplate

Tool: `tools/sleep-test/susp-test.sh` (one `echo mem > /sys/power/state` with an RTC alarm as the
safety net, log in `/var/lib/j49/susp.log`) and `run-off.sh` (heating off around it: nobody
controls the valve while the head unit is suspended, and the script refuses with heat demand on).
The backplate was streaming its 1 Hz sensor frames the whole time.

| test | ttyS2 `power/wakeup` | asleep | woken by |
|------|----------------------|--------|----------|
| 1 | disabled | 2 s | IRQ 48 (GPIO bank of the ring sensor); the ring was touched |
| 2 | disabled | 60 s | IRQ 48 again, the ring was touched; **not** by the backplate |
| 3 | enabled | under 3 s | IRQ 144 `49020000.serial:wakeup`; ring counters unchanged |

Observed:

- The wake interrupt from the DTS (`interrupts-extended` with the UART3 RX pad) is there, but it
  only wakes when **both** switches are on: `.../49020000.serial/power/wakeup` (on by default) and
  `.../49020000.serial/tty/ttyS2/power/wakeup` (off by default). With the second one enabled a
  frame from the backplate wakes the head unit within a second; `pm_io` in `/proc/interrupts`
  counts it.
- The ring (rotation and click) wakes it, and the RTC alarm did so in earlier tests.
- Every suspend ends with "Powerdomain (per_pwrdm) didn't enter target state 1", the same for
  `core_pwrdm`, and `echo mem` returns an error although the board did sleep. PER and CORE stay
  on, so the saving of this suspend is small. Not measured yet. (State on 28 November: the core
  power domain is the one that still does not reach its low state; see the top.)
- `twl4030_usb_suspend` prints `regulator_disable` warnings with a stack trace at every suspend.
- After the wake `bpd`, `j49-screen` and `j49-web` ran on as before.

## The backplate's quiet mode (firmware AMBER_BP 1.0.26 and tests of 2026-11-26)

From the disassembly (observed in the image):

- `0xa1 <u16 seconds>` calls the quiet function (0x08007768): flag 0x20000c48 = 1, the sleep time
  is stored, and the state word 0x200022d4 becomes 0. The head-unit watchdog is loaded with
  seconds + 1800. No payload or 0 means 7200 s.
- **Every valid frame from the head unit ends it**: the receive path (0x08001c06) sees state != 2,
  calls the quiet function with 0 and sets the state to 2. So `0xa1` has to be the last frame.
  `bpd` sends `0xa1` and `0x83` together every 15 s as its keepalive, which is why the backplate
  never went quiet with us.
- `0xa4 <u16 mask>` only stores the mask (0x20000c50). While quiet, events are OR-ed into
  0x20000c4c, and the first one that is in the mask sets the wake flag (0x20000c64).
- `0x8b` ("MCU mode" in nlclient) is not handled by this firmware at all.

Tests, with the quiet request built into `bpd` (`echo "<seconds> <mask hex>" >
/run/bpd/quiet-request`; it sends `0xa4`, then `0xa1`, then nothing, and logs every byte):

| test | result |
|------|--------|
| mask 0x0001 (timer), 20 s, awake | no byte at all for 19.5 s; then single `0x00` bytes, about 60 per second, until we spoke (1227 in 20 s) |
| the same, then `0xa2` | the backplate answers at once with its buffers (`0x02`, `0x22`, `0x23`, `0x0c`, `0x38`, `0x2f`) and streams again; no new handshake needed |
| mask 0x0001, 40 s, **then suspend** (ttyS2 wakeup enabled, RTC alarm 100 s as safety net) | asleep 38 s, woken by IRQ 144 `49020000.serial:wakeup`; ring counters unchanged; afterwards everything ran on |

Observed: the wake-up signal of the backplate is that run of `0x00` bytes on the serial line, not
a frame. Inferred: it keeps sending them until the head unit speaks. Not tried yet: the other
mask bits (PIR 0x0008, temperature 0x0004, ...) and how long the buffers hold.

## Kernel bug found on the way: reopening ttyS2 can panic

Twice that evening the head unit rebooted during these tests. The oops partition (`mtd14`) has
both: `omap3_l3_app_irq` (a bus error on the L3 interconnect) while `bpd` was in
`omap_8250_startup` opening `/dev/ttyS2`, then "Kernel panic - not syncing: Fatal exception in
interrupt" and the reboot after 10 s (`panic=10`). Both times `bpd` had been stopped, other
programs (`bpd send`, `bpd sniff`, `cat`) had used the port, the backplate was quiet or sending
its `0x00` wake-up bytes, and `bpd` was started again. Ordinary `systemctl restart bpd` with the
stream running has never done this. Which register access faults is unknown. Until it is found:
do not run the quiet mode from outside `bpd` (`quiet-test.sh`, `quiet-raw.sh` are kept only as a
record of how the crash was produced); the request file keeps the port open and did not crash.

**4 December 2026, in normal use (thermostat A on the wall):** the same panic, 518 s after a
start at about 05:48 (the oops partition: process `bpd`, `omap_8250_startup`, `omap3_l3_app_irq`).
`bpd` only opens the port when it starts, so `bpd` had stopped and systemd had started it again.
Why it stopped is not known: the journal is in RAM and was lost. This time the head unit did not
come back after the 10 s: the screen stayed fully white, every pixel (why white is not known)
until a restart by hand three hours later. The battery was low (3.60 V afterwards).
What changed:

- `bpd sensors` opens the port once and never closes it while it runs. An error in a session (or
  a panic in it: `panic = "unwind"` in Cargo.toml) does not stop `bpd`: it waits 4 to 64 s and
  does the handshake again on the same open port.
- `j49-logkeep` keeps the newest log lines in `/var/lib/j49-log/messages` (and `messages.1`, at
  most 256 kB each) on the root partition, without the raw frames of the backplate, without the
  second copy of each kernel line (through syslog), and of a kernel warning only its WARNING line
  (the omapdrm warning at every suspend filled the files within hours, 7 December). At each start
  the last 64 kB of the previous start go to `previous-boot`. A persistent
  journal is not possible: jffs2 has no writable mmap. The `log` partition is not used: it holds
  the stock software's pages (our ECC cannot read them) and a jffs2 mount of it fails with ENOMEM
  (an order-4 allocation in `jffs2_sum_init`).

## WiFi through the sleep: wake on MQTT, the web page and SSH (2026-11-26)

Before: on kernel #21 `iw phy` listed no wake-on-WLAN and the driver powered the WL1271 off at
suspend. Cause: no `keep-power-in-suspend` on the chip's MMC host. With the kernel of 9662f157
(flashed that evening) `iw phy` shows "wake up on pattern match, up to 5 patterns of 1-91 bytes,
maximum packet offset 0 bytes".

`tools/sleep-test/wowlan.sh` sets three patterns: a TCP packet from the broker's address and
port, a TCP packet to our port 80, one to our port 22. Patterns must start at byte 0 of the
Ethernet frame (the 12 address bytes are given as "not compared"), and the phy is `phy1`, not
`phy0`, because the driver is bound twice at boot.

Tests, head unit on USB, RTC alarm as the safety net, wake IRQ 48 (the GPIO of the WL1271) each
time:

| patterns | what was sent | result |
|----------|---------------|--------|
| SSH only | nothing for 36 s, then the PC opens port 22 | asleep 40 s; the connection came on the second try, 4.6 s after the first SYN |
| SSH only | three pings while asleep | no answer, no wake |
| MQTT only | Home Assistant sets the target temperature while it sleeps | asleep 33 s; awake about 2 s after the command, `j49-mqtt` applied it in the same second, the MQTT connection and the WiFi association were never dropped |
| web + SSH, and all three | nothing on purpose | woke after 2 to 26 s: something polls port 80 (a browser tab with the page open asks every 3 s) |

Observed problems:

- Every resume logs `wlcore: ELP wakeup timeout`, `acx default rx filter enable failed: -5`,
  `resume: wake up conditions failed: -5`. Once that ended in a firmware restart and a new
  association (1.5 s); the other times the association stayed.
- A suspend interrupts blocking reads with EINTR. `j49-mqtt` took that as a broken connection and
  waited 30 s before it connected again; fixed.
- An open web page keeps the device awake. The page has to stop polling when it is not looked at,
  or port 80 must not be a wake pattern.

Unknown: behaviour over hours (ARP while asleep, the router's idle timeout, DHCP renewal), and
the saving, since PER and CORE still do not reach retention.

## The sleep manager (j49-sleep)

`tools/j49-sleep`, service `j49-sleep.service`. **On unless switched off** (since 27 November 2026; before that it was off unless enabled): `j49-sleep on|off|status`,
the switch "Sleep" on the web page (it warns before it switches sleeping off), or the MQTT
switch "Sleep allowed"
(`/var/lib/j49/sleep`: `enabled=`, `idle=` 20 s, `max=` 1500 s, `max_heat=` 300 s, `motion=` near,
`low_batt=` 3.60 V).
`wake=mqtt,web,ssh` says what may wake the head unit over WiFi (any of the three; an empty value
means nothing, the chip stays on the network all the same). After a wake over WiFi `j49-sleep`
looks for a few seconds at what came in and names the cause `mqtt`, `web`, `ssh` or `ring` (the
ring sensor shares the interrupt line); `wifi` when it could not tell.
`motion=near` (the default since 27 November 2026) wakes the head unit only for the near
movement sensor, `on` also for the far one (the whole room), `off` for neither. With `on`, a
thermostat in a living room was woken every few seconds to a minute for as long as somebody was
in the room. What the stock firmware asks the backplate for when it sleeps was not captured.

It suspends only when all of this holds: enabled; up for 2 minutes; awake for `idle` seconds; the
panel is asleep; `bpd` reports no switch pending and no waiting time (heat that is on does not
keep it awake, since 28 November 2026); no SSH session
(more than one `dropbear`); no web login question open and no request to the web page in the last
minute. Otherwise `/run/j49-sleep.state` names the reason (`why=`).

It also waits while WiFi is wanted but has no address yet (`why=wifi`, at most 3 minutes after a
wake). Without that it slept right after a boot, before the access point had let it in: no wake
patterns could be set, the chip lost the network in every sleep, the next sleep began before it
was back, and the device could not be reached while asleep (seen 2026-11-26, the first night on
the real backplate).

How long: `max`, but at most `max_heat` (default 300 s) while the mode is "heat" (the control loop has to look again),
and at most 0.8 of the MQTT keep-alive (the broker gives up at 1.5 times; `j49-mqtt` pings at
once after a wake). The default keep-alive is 600 s (480 s of sleep at most) since 27 November
2026; with the 60 s it was before, a thermostat with a broker set woke every 48 s.

**Battery saving mode** (since 30 November 2026, after the night in the note at the top): below
`low_batt=` (default 3.60 V; `0` = never) the battery voltage, as Home Assistant gets it, the
daemon does not wait three minutes for a network before it sleeps, and stays awake at most 10 s
after a wake. When there is no network then, it switches the WiFi off (wpa_supplicant stopped,
`wlan0` down; the owner's WiFi switch is not touched), so no resume starts the chip's firmware
again. Above `low_batt` + 0.10 V the mode ends and the WiFi is switched on again (the same steps
as the WiFi switch on the screen). With a network the WiFi stays on in the mode. The log says
when the mode starts and ends; `/run/j49-sleep.state` has `saving=1` while it is on. Tried on a
device on 30 November 2026 (with `low_batt=4.0`): the mode starts and ends. **Not tried on a
device:** the WiFi off and on again without a network.

**Long sleep** (since 5 December 2026): below `long_batt=` (default 3.50 V; `0` = never) every
sleep lasts as long as allowed (`max=`, 1500 s): no shorter sleep for the heat mode (the
backplate holds the switch and wakes the head unit when the temperature changes) and none for the
MQTT keep-alive (the broker then marks the thermostat offline between wakes; `j49-mqtt` connects
again at each wake). The saving mode is on as well. It ends above `long_batt` + 0.15 V. On the
wall the battery only charges while the head unit sleeps. `/run/j49-sleep.state` has `long=1`,
and also `battery=` and `i2c_stuck=`; in Home Assistant the sensor Battery mode says normal,
saving or long.

**Battery trend** (since 5 December 2026): every 10 minutes, while awake with the screen off,
the battery voltage goes into `/var/lib/j49/battery.hist` (the last 6 hours; it survives a
restart). The trend is the change over the last 4 hours, in V per 4 hours (the mean of the last
three values minus that of the first three, scaled to 4 hours); it is known after 3.5 hours of
values. In Home Assistant: the sensor Battery trend (4 h); in `/run/j49-sleep.state`: `trend=`.
Below 0 and with the battery below 3.80 V (`trend=on`, the default): the saving mode, and below
`trend_long_batt=` (3.70 V) also the long sleep. It ends when the trend is above +0.01 V per 4
hours again, or the battery is at 3.85 V or more (a full battery on a charger stays at one value,
its trend never rises above 0).

**A lost network** (since 9 December 2026, as the stock software does it: its `nlclient` has a
"network disconnect backoff" and switches the WiFi off only "due to low battery"): the WiFi stays
on and the head unit goes on sleeping. At a wake after 1, 2, 5, 10 and then every 20 minutes it
tries again (`wpa_cli reassociate`) and stays awake up to 45 s for an address. After a boot it
waits up to 3 minutes. The WiFi goes off only below 3.45 V, and on again when the last three values of the battery
history (every 10 minutes, screen off) are all at 3.60 V or more: a single value read just after
a long sleep is higher than the battery holds awake (3.60 V at a wake, 3.51 V a minute later on
10 December), and the WiFi went on and off. While an update runs the WiFi is never switched off. Before, the
saving mode switched the WiFi off as soon as the network was gone, and it stayed off until the
battery was back (thermostat B on 9 December). An address on `wlan0` is no proof of a link: an access point that drops a sleeping thermostat
leaves it in place (thermostat B on 9 December: bars on the screen, unknown to the access point).
So after each wake and every minute `j49-sleep` asks the router with one ARP request (the stock
software runs `arping` for the same; the router does not answer ping); no answer counts as no
network (`net_ok=0` in the state file, the WiFi icon and the IP on the status page then show it).
In Home Assistant: WiFi outages (since the start)
and Last WiFi outage (seconds); in `/run/j49-sleep.state`: `net_outages=`, `net_last_outage=`,
`net_down=`.

**Shown:** while the saving mode or the long sleep is on, the dial shows a battery with a
warning triangle with an exclamation mark over its left end, left of the WiFi icon, in grey. In Home Assistant: the binary sensor Battery saving, and the sensor Battery mode.

The battery is read in a thread of its own (every 20 s). On 4 December 2026 the I2C bus of the
power chip got stuck on a thermostat: every read of the battery hung, `j49-sleep` hung with it,
the head unit never slept again and its battery ran down. Now the daemon goes on without a
battery value, and `i2c_stuck=1` says why.

One sleep: wake patterns into the WiFi chip (MQTT broker, port 80, port 22); ttyS2 wake-up on;
when the backplate is there, a quiet request to `bpd` with wake mask timer + temperature (+ PIR
near-PIR unless `motion=off`, and PIR when `motion=on`), and it waits for `/run/bpd/quiet`; RTC alarm as the safety net;
"asleep" in the state file and 2.6 s for `j49-mqtt` to send it; `mem`. After the wake it writes
`/run/bpd/quiet-end` (bpd talks again) and records the wake interrupt: `backplate`, `wifi` (the
GPIO bank of the WL1271; the ring sensor is on it too) or `timer`. A wake when the asked time
is over counts as `timer`. When the RTC cannot be read after a resume (the I2C bus of the power
chip is stuck, see the top), `j49-sleep` restarts the board; that was not yet seen at work.

`bpd` ends its quiet mode on that file, on a run of `0x00` bytes from the backplate (its wake-up
call), on a frame, or after the time.

The panel does not come on at a wake by itself. It lights for the ring (turn or click), for motion
reported by the backplate, for a web login question, for `say`, and for `wake` on the FIFO (the
MQTT switch "Screen"). A wake by a network packet, the timer or a temperature event leaves it dark.

Tested 2026-11-26 on USB, without a backplate: enabled, it suspended by itself 25 s later, slept
50 s, was woken by a temperature set in Home Assistant and applied it 2 s later.

Tested the same evening on the test backplate (`max=60`, `motion=off`, wake mask 0x0005): the
daemon put the backplate in quiet mode, slept 59 s and was woken by the backplate's timer; `bpd`
went on without a new handshake. Other sleeps of that run ended early through the ring (it was
in use) and once after 1 s, which is why the daemon now waits 1.5 s between the quiet request
and the suspend. **Not tested** at that time: wake by motion and by temperature, heating that starts while
asleep, hours of running, and what it saves.

Since 27 November 2026 it runs on a real backplate with a Heat Link. Seen there: the WiFi chip
was restarted by the driver on 24 of 32 resumes ("ELP wakeup timeout", "HW watchdog interrupt
received"). The problems that are open are in the note at the top.

## What is needed before the head unit may sleep by itself

This list was written on 26 November 2026, before the sleep manager was switched on by
default. It is kept as the record; each point says where it stands now.

1. Done (see above): the backplate goes quiet with `0xa4` + `0xa1` as the last frame, and wakes
   the head unit from suspend. Open: the wake mask bits other than the timer, and the kernel bug.
2. Heating while asleep. Decoded on 28 November 2026 (see `backplate-heatlink-flow.md`): the
   backplate of the Heat Link has no safety temperature, but it holds the switch while the head
   unit is silent and its watchdog switches the heat off after the quiet time plus 30 minutes.
   So `j49-sleep` sleeps with the heat on too (at most `max_heat`, default 300 s, at a time
   while the mode is "heat"), and stays awake only while a switch is pending. Seen on a device
   on 28 November 2026: sleeps of up to 480 s with the heat on, and a battery voltage that
   stayed about level over an hour. That is one hour on one unit, not a proof that the battery
   holds.
   Every early wake by the backplate is logged with what was seen right after it
   ("movement" or not, the temperature before and after), to find out how well the wake on
   temperature works; then the 300 s can go up.
3. The core power domain must reach its low state, or suspend saves little. Open.
4. Done: `j49-sleep` (above). It runs on a backplate since 27 November 2026, but not reliably
   (see the top).
5. The backplate resets the head unit after about 29 minutes without `0xa1`: the maximum sleep
   time has to stay below that, or be set with `0xa1` itself.

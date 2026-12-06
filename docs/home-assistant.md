# The J49 in Home Assistant

`j49-mqtt` announces one device, "J49 thermostat <last four of the MAC>", by MQTT discovery (topics and their meaning:
`thermostat.md`). This file has what does not come by itself: cards for the dashboard.

The names of the entities follow the language of the device (`mqtt.*` in `tools/lang`); below are
the English ones. Entity ids are made by Home Assistant from the names when it first sees the
device, so yours may differ.

The device page in Home Assistant has a link "Visit" to the web page of the thermostat
(`configuration_url`, the address the device has when it connects to the broker).

## The week schedule

Entities:

- `Week schedule` (sensor): its state is the number of time points; its **attributes** are the week,
  `mon` .. `sun`, each a list of `{"time": "06:30", "temp": 20.0}`. They come from the topic
  `j49/schedule/week`.
- `Schedule Monday` .. `Schedule Sunday` (text): one day as text, `06:30 20.0, 08:30 17.0, 22:30
  16.0`. As many time points as you like, up to 12 a day; an empty text is a day without changes.
  Editing a field changes that day on the device. A text that cannot be read is refused and the
  field shows the old value again.
- `Schedule` (switch): follow the schedule or not.

To change several days at once, from an automation or a script, publish JSON to
`j49/schedule/week/set`; days that are not named keep what they have:

```yaml
action: mqtt.publish
data:
  topic: j49/schedule/week/set
  qos: 1
  payload: >-
    {"sat": [{"time": "08:00", "temp": 20.5}, {"time": "23:00", "temp": 16}],
     "sun": [{"time": "09:00", "temp": 20.5}, {"time": "23:00", "temp": 16}]}
```

A day may also be written as pairs, `[["08:00", 20.5], ["23:00", 16]]`, or as the day text.

### A card that shows the week

A Markdown card, no extra components. Not tried in Home Assistant yet; the entity id is the one
Home Assistant derives from the names and may differ on your system.

```yaml
type: markdown
title: Week schedule
content: |
  {% set s = 'sensor.j49_thermostat_week_schedule' %}
  {% set days = [('mon','Monday'),('tue','Tuesday'),('wed','Wednesday'),('thu','Thursday'),('fri','Friday'),('sat','Saturday'),('sun','Sunday')] %}
  | Day | Time and temperature |
  |:---|:---|
  {% for k, name in days -%}
  | {{ name }} | {% for p in state_attr(s, k) or [] %}**{{ p.time }}** {{ p.temp }}°{{ ' · ' if not loop.last }}{% endfor %} |
  {% endfor %}
```

### A card to edit it

```yaml
type: entities
title: Edit the schedule
entities:
  - switch.j49_thermostat_schedule
  - text.j49_thermostat_schedule_monday
  - text.j49_thermostat_schedule_tuesday
  - text.j49_thermostat_schedule_wednesday
  - text.j49_thermostat_schedule_thursday
  - text.j49_thermostat_schedule_friday
  - text.j49_thermostat_schedule_saturday
  - text.j49_thermostat_schedule_sunday
```

A graphical editor inside Home Assistant (dragging blocks in a week grid) needs a custom card; the
web page of the device (`http://<device>/`) has an editor with rows per time point.

## Other things worth a button

- `Away` (switch) and the preset "away" of the climate entity are the same setting.
- `Tune` (select) plays a tune; `Tune (RTTTL)` takes a melody of your own. (A screen program that can speak adds a text field `Say`.)
- `Sleep allowed`, `Sleep state`, `Last woken by`: see `sleep-j49.md`.

## Diagnostics of the buses

**Where to see them:** Settings > Devices & services > MQTT > the thermostat: the card
**Diagnostic** on the device page lists them, with their history. Home Assistant does not put
diagnostic entities on its automatic dashboard and does not give them to Assist; add the ones you
want to a dashboard card (an Entities card or a History graph) yourself.

The diagnostics do not keep the thermostat awake: they are measured while it is awake anyway and
go out with the full round of values (every 60 s while awake, and after each wake).

On the thermostat in Settings > **Diagnostics**, or on its web page under MQTT: **Diagnostics**
(`on` in `/var/lib/j49/debug`; `diagnostics=on` in `/var/lib/j49/mqtt.conf` does the same). It
also makes the screen program log every click of the ring (page, row, edit, mode before and
after), which `j49-logkeep` keeps on flash. The thermostat then announces diagnostic sensors for its internal
links; switched off again, the sensors are removed from Home Assistant.

| Sensor | What |
|---|---|
| I2C 0 (power chip) state | `ok`, `stuck` (a read of the power chip did not come back for 10 s) or `unknown` |
| I2C 0 / 1 / 2 errors | errors in the kernel log since the start, per bus: 0 the power chip (TWL4030), 1 the ring sensor, 2 the backlight driver |
| UART backplate sent / received / errors | bytes on `ttyS2` and its framing, parity, overrun and break errors (`/proc/tty/driver/serial`) |
| Backplate handshakes / session errors | how often `bpd` did the handshake, and how often a session ended in an error (`/run/bpd/link`) |
| Backplate data age | seconds since `bpd` last wrote what the backplate measured |
| SPI 0 (screen) / SPI 1 (Thread radio) messages, errors, time-outs | the statistics of the SPI controllers |
| SPI errors in the kernel log | SPI messages with an error since the start |

The battery is read in a thread of its own. When the I2C bus of the power chip is stuck (seen on
4 December 2026: the thermostat could not sleep any more and its battery ran down), MQTT keeps
working and the state sensor says `stuck`. An automation can warn on that: only a cold restart
(hold the ring for 10 to 15 s) frees the bus.

# Heating and cooling: modes, equipment, the US backplate

**State (1 December 2026):** the control (`tools/bpd/src/hvac.rs`) and the modes on the screen,
the web page and in Home Assistant are written and tested on a PC; on the EU backplate (the
Heat Link) the heating runs as before. **Switching on a US backplate has not been tried: we have
none.** The mapping below comes from static analysis of the stock software. If you have a US
backplate, `j49-report` (or the web page, Device > Report for the developers) makes a report of
what it tells about itself; please send it.

## Modes

| Mode | What |
|---|---|
| Off | nothing; frost protection still heats below the frost temperature |
| Heat | heat to the heat target |
| Cool | cool to the cool target |
| Auto | heat below the heat target, cool above the cool target; the cool target stays at least 1.5 C above the heat target |

The thermostat offers the modes the equipment allows (`/run/bpd/hvac`, `modes=` as bits: 1 off,
2 heat, 4 cool, 8 auto). The EU backplate heats only. **Cooling over MQTT**
(`cool_virtual=on` in `/var/lib/j49/thermostat`; on the thermostat under Settings > Cooling via
MQTT, and on the web page under Thermostat): on a
backplate that cannot cool, the modes Cool and Auto are offered all the same, the thermostat
decides when it would cool and publishes it over MQTT (`climate/action` = `cooling`; in Home
Assistant the action of the climate entity), and nothing is switched. For an air conditioner of
your own, driven by an automation. Switching it off while the mode is Cool or Auto puts the mode
back to Heat.

**On the dial** heating fills the ring from the left up to the heat target, cooling from the
right down to the cool target; an arc is in its full colour while it runs, paler while it waits.
In mode Auto both arcs are there, each with its knob, and the two targets stand side by side, the
same size: the heat target in the heat colour with HEAT under it, the cool target in the info
colour with COOL under it (as the original Nest, Ecobee and the Home Assistant card do it). While
one side runs, the other is faint (its number grey). Turning the ring moves both targets
together; the cool target alone is set in the menu (**Cool to**, a row that is there only while
cooling is offered: click, turn, click), on the web page or in Home Assistant. A face of a theme
can show the same with `{auto}`, `{heat_to}` and `{cool_to}`.

## Equipment and what is switched

A conventional system: W1 heat stage 1, W2 heat stage 2, Y1 cool stage 1, Y2 cool stage 2, G the
fan (on with cooling; a furnace runs its own fan while it heats). A heat pump (an O/B wire): Y1/Y2
are the compressor for heating and cooling, O/B chooses the direction (`ob=o`: energized for
cooling, most brands; `ob=b`: energized for heating), W1/W2 are auxiliary heat; G runs with the
compressor. Settings in `/var/lib/j49/thermostat`: `mode`, `setpoint` (heat), `cool_setpoint`,
`fan=auto|on`, `ob=o|b`, `cool_virtual=on|off`.

Rules: a second stage starts after the first ran 10 minutes and the room is still 1 C off, or at
once at 2 C; never straight from heating to cooling or back (first everything off); a compressor
(cooling, or a heat pump) stays off at least 300 s; one pass switches what goes off first, then
O/B, then the fan, then the stages on (the order of stock nlclient); O/B keeps its position while
nothing is called for.

## The US backplate (from the stock software, static analysis, 1 December 2026)

Firmwares BP_D2 4.2.8 (Backplate-2.0 to 2.20) and BP_D2D 4.2.8 (2.20 to 2.30), in
`nlbpfirmware.plist` Production[0] and [3]; the same code base as AMBER_BP (EU).

**The circuit of `0x82` is the byte index in MSG_WIRES (`0x0004`, 13 bytes):**

| byte / circuit | wire | switched |
|---|---|---|
| 0 | W1 | heat stage 1 (conventional), aux heat (heat pump); the Heat Link on the EU backplate |
| 1 | Y1 | cool stage 1; the compressor of a heat pump |
| 2 | G | fan |
| 3 | O/B | reversing valve |
| 4 | AUX/W2 | heat stage 2 (conventional), aux heat without W1 |
| 7 | Y2 | cool stage 2; heat pump stage 2 |
| 8, 9, 10 | C, Rc, Rh | not switched |
| 11 | STAR (*) | by its type: emergency heat, humidifier, dehumidifier, W3, water heater, G3 |
| 5, 6, 12 | unnamed | unknown |

Bit 0 of a byte: the wire is there; bit 7: its fuse is blown. The firmware accepts circuits 0, 1,
2, 3, 4, 7, 11 (mask 0x89f), only after the wire ACK (`0x8f`, which must match its own wire
detection bit for bit, else every `0x82` is ignored), and does not check that a wire is there or
that Y and W are not on together. BP_D2 acknowledges a switch at once; BP_D2D acknowledges "off"
at once and "on" after a pre-charge of six ticks (period unknown), and has over-current handling.
The outputs are solid-state switches (a square wave on two pins per circuit), not relays.

In nlclient: the thermostat never asks for O/B itself; it is set from the stages (a cool stage on:
the orientation; a heat stage on: the other position; idle: kept). Timings: 300 s for cooling,
180 s for heating (300 s with a heat pump), a 150 s compressor lockout. Evidence (addresses in
nlclient 5.9.x and in the firmware images) is in the commit that added this file.

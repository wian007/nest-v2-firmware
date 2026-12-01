# J49: our own software on a Nest Learning Thermostat (2nd generation)

A second-generation Nest thermostat (board name J49: TI OMAP3630, 64 MB RAM, round 320x320 panel)
that runs a current Linux and our own thermostat software instead of the stock firmware. No cloud:
it controls the heating by itself, and it is reached over the home network.

> [!WARNING]
> ## Pre-release: it works on our own thermostats, it is not finished
>
> State on 29 November 2026:
>
> - **The battery on a backplate holds.** With the releases of 27 November it ran empty within
>   about a night. Since the fix of 28 November (the WiFi chip is kept out of its deepest sleep
>   state while the head unit sleeps) one thermostat on a real backplate, heating a house, kept
>   its battery between 3.85 and 3.90 V for 24 hours, a night included, without losing WiFi
>   and without a restart.
> - **That is one thermostat.** Why the chip fails in its deepest sleep state is not known.
>   Watch the battery voltage in Home Assistant the first days: when it falls below about
>   3.6 V and keeps falling, go back to the stock firmware.
> - **It switches real heating and has no warranty.** A backup made with the installer brings
>   the stock firmware back.
>
> What is known about sleeping and what is still open: [docs/sleep-j49.md](docs/sleep-j49.md).

**Install: <https://wian007.github.io/nest-v2-firmware/>** (the installer page; it makes a backup
first and can put it back). Guide: [docs/install.md](docs/install.md).

**Make a theme: <https://wian007.github.io/nest-v2-firmware/theme.html>** (the theme maker: the
screen of the thermostat in the browser; save the theme as a file and choose it on the installer
page). Guide: [docs/themes.md](docs/themes.md).

**Your own screen in Slint:** a skin is the screen program built with Slint pages of your own; a
GitHub workflow builds it and the web page of the thermostat installs it. Guide:
[docs/skins.md](docs/skins.md).

## Supported hardware

At the moment **only the UK/EU version** of the 2nd-generation thermostat is supported:

- The backplate that connects with **two wires (T1/T2) to a Heat Link**. Its firmware is
  `AMBER_BP 1.0.26`; the thermostat shows it as Backplate-3.x.
- **Heating only**, with one switch circuit: heat on or heat off through the Heat Link.

Not supported:

- The **US backplates**, where the wires go straight to the HVAC equipment. Their firmware
  (`BP_D2`, `BP_D2D`) was only read, not run with our software.
- **Cooling, fan, heat pump, hot water**, and every other circuit than the one for heat.

The details are in [docs/backplate-heatlink-flow.md](docs/backplate-heatlink-flow.md). What may
come later is in the [roadmap](#roadmap).

<p>
<img src="docs/img/splash.png" width="190" alt="The start screen with the J49 logo">
<img src="docs/img/home.png" width="190" alt="The dial: target and room temperature">
<img src="docs/img/menu.png" width="190" alt="Menu">
<img src="docs/img/status.png" width="190" alt="The status page">
</p>
<p>
<img src="docs/img/lang.png" width="190" alt="The language question of a first start">
<img src="docs/img/wifi.png" width="190" alt="WiFi setup: a QR code to join the access point">
<img src="docs/img/install.png" width="190" alt="The installer at work">
<img src="docs/img/rescue.png" width="190" alt="No system to start: waiting for the installer">
</p>
<p>
<img src="docs/img/status-2.png" width="190" alt="The status page, scrolled down: battery, memory, flash, system, version, kernel">
<img src="docs/img/settings.png" width="190" alt="Settings">
</p>

The web page of the thermostat: [a picture](docs/img/web-page.png).

> **Before you use this:** it replaces the firmware of your thermostat and switches real heating.
> It is a hobby project without warranty and it is not affiliated with Google or Nest. Read the
> [disclaimer](DISCLAIMER.md) first.

## What it does

| | |
|---|---|
| **Heating** | Heating only, through a Heat Link ([supported hardware](#supported-hardware)). Reads temperature, humidity, motion and light from the backplate and switches the Heat Link through it. Hysteresis, minimum on/off times (boiler or valve), frost protection, a week schedule, away mode. |
| **Screen** | A dial like the thermostat card of Home Assistant: target and room temperature, what the heating does, clock, WiFi. The ring sets the temperature; a click opens a menu for mode, schedule, away, status and settings. English or Dutch. |
| **Web page** | `http://<device>/`: temperature, away, schedule editor, MQTT broker, WiFi networks, device settings. Login has no password: the browser shows a code and somebody confirms it on the device with the ring. |
| **Home Assistant** | MQTT with discovery: a climate entity, sensors, the schedule per day and as JSON, away, volume, brightness, sleep state, tunes on the piezo. |
| **Sleep** | Suspends when idle, also while the heat is on (the backplate holds the switch). The backplate wakes it (timer, temperature, motion near the device); the WiFi chip wakes it for MQTT, the web page and SSH. On unless switched off. Not reliable yet: see the warning at the top. |
| **WiFi setup** | A thermostat without a network opens a hotspot `J49-setup-XXXX`; the home network is added on the web page. |

Heating is off until it is switched on (`mode=off`). Sleeping is on unless it is switched off.

## Status

**Not ready for production: see the warning at the top.** The battery on a backplate and the
sleep are the open problems; [docs/sleep-j49.md](docs/sleep-j49.md) says what is known and what
is being tried.

Done on a thermostat:

- Everything in the table above. Since 27 November 2026 it runs with us as a trial on a real
  backplate with a Heat Link: it does switch the heating, but it does not hold out there (see
  the top).
- The install from the [installer page](docs/install.md) in the browser, on two thermostats,
  also from Chrome on an Android phone. Putting a backup back was done several times, from a
  computer and from an Android phone.
- The kernel update over USB (DFU) from the running system, without the ring gesture.
- Adding the home network through the WiFi setup hotspot.

The installer page installs release `v2026.11.30` (releases are `vYYYY.MM.DD`, test versions
`vYYYY.MM.DD-preN`; see [docs/update.md](docs/update.md#names-of-versions)). Its kernel is that of
`v2026.11.30-pre2` with the installer program changed (larger files: the fonts of a theme). Its
programs ran on two thermostats. Not yet tried on a thermostat: putting a theme with its fonts on
from its web page or from the theme maker (that needs a login confirmed on the device), and an
install with these exact files.

An update over the network was done on one thermostat on 28 November 2026: from a build
of that evening to the test version `v2026.11.28-pre3`, written into the other slot, started as a trial
and confirmed by itself, with the settings and the WiFi network carried over. The fall back to
the old system was tried too: a trial that did not confirm itself was left at the next restart. See [docs/update.md](docs/update.md).

Open or not verified:

- Sleep. After some wake-ups the bus to the power chip is stuck and WiFi is lost until a
  restart. The WiFi chip is restarted by its driver on most wake-ups; the cause is not found.
  The core power domain does not reach its low state, so a sleep saves less than it should.
- A kernel panic when the backplate serial port is reopened in one specific situation.
- The 802.15.4 radio (it runs Nest's own stack, not Thread or Zigbee; only explored).
- Long runs in general.

Each document below says what was checked and what was not.

## Roadmap

A list of open work, without dates and without promises.

- US backplates (wires straight to the HVAC equipment).
- Cooling, and the other HVAC circuits: fan, heat pump, hot water.
- The MQTT connection kept alive in the WiFi chip, so the head unit does not wake for it (the
  stock firmware does this for its own connection).
- A signature on the images of an update.
- A second copy of the kernel that the boot loader falls back to, so that a kernel update over
  the network cannot leave a thermostat that needs USB.
- The installer on Windows without Zadig.
- A longer measurement of the battery, on more than one thermostat.

## The parts

| Program | Role | Details |
|---|---|---|
| `bpd` | Talks to the backplate over the serial line; the thermostat control loop | [thermostat](docs/thermostat.md), [protocol](docs/backplate-protocol.md), [Heat Link](docs/backplate-heatlink-flow.md) |
| `j49-screen` | The panel, the ring, the piezo, drawn with Slint (`j49-screen-slint`). The program is a library (`tools/j49-screen`) with a skin that draws the pages, so a [skin of your own](docs/thermostat.md#a-skin-of-your-own) can replace them; the look is a [theme](docs/themes.md) | [thermostat](docs/thermostat.md) |
| `j49-web` | Web page on port 80 | [thermostat](docs/thermostat.md#web-page-j49-web) |
| `j49-mqtt` | MQTT and Home Assistant discovery | [thermostat](docs/thermostat.md#home-assistant-j49-mqtt), [cards](docs/home-assistant.md) |
| `j49-sleep` | Decides when to suspend | [sleep](docs/sleep-j49.md) |
| `j49-wifi` | Opens a WiFi hotspot for setup when no network is configured, or from Settings on the device | [thermostat](docs/thermostat.md#wifi-setup-hotspot-j49-wifi) |
| `j49-update` | Installs a new root file system over the network (done once on a thermostat) | [updates](docs/update.md) |
| `j49-dfu` | Reboots into the U-Boot download mode | [updating](tools/dfu-install/update-from-linux.md) |

They are small Rust programs without a framework, and they do not call each other. The interface
is a handful of text files: settings in `/var/lib/j49/` (`thermostat`, `schedule`, `mqtt.conf`,
`sleep`, `update`), state in `/run/` (`/run/bpd/heat`, `/run/bpd/sht20`, `/run/bpd/power`, ...). `bpd` is the only one that
decides about heat; the others read state and write settings. The formats are in
[docs/thermostat.md](docs/thermostat.md).

## Build

On NixOS (or anything with Nix and Docker). The flake provides `kas`, the cross compilers and a
Rust toolchain; the Yocto build runs in the official container.

```bash
nix develop

# the whole image (kernel 6.6.64, systemd, all programs): build/tmp/deploy/images/nest-j49/
env KAS_CONTAINER_ENGINE=docker kas-container build kas/nest-j49.yml

# one program, static, to copy onto a running device
cd tools/bpd && cargo build --release --target armv7-unknown-linux-musleabihf

# its unit tests, on the PC
cargo test --release --target x86_64-unknown-linux-gnu
```

Yocto release: blacksail. Layers: openembedded-core, meta-yocto, meta-openembedded and `meta-j49`.

## Install and update

- **First install on a stock Nest:** open the **[installer page](https://wian007.github.io/nest-v2-firmware/)**
  and read the guide, [docs/install.md](docs/install.md), next to it. The page runs in the
  browser (Chrome or Edge on a computer, Chrome on Android, over USB): it makes a full backup, writes the boot loader and installs
  the system; it can also put the backup back. The first, command-line route is in
  [tools/dfu-install/README.md](tools/dfu-install/README.md): it is kept for its hardware
  notes and is not the way to install now.
- **Update over the network:** [docs/update.md](docs/update.md). `j49-update` writes a new root
  file system into the other slot and starts it as a trial. Done once on a thermostat
  (28 November 2026), and so was the fall back to the old system. The kernel is a separate order
  (`j49-update kernel`), done once on a thermostat on 29 November 2026; it has no fall back,
  and a thermostat with a kernel from before that day needs USB once.
- **Update by hand:** [tools/dfu-install/update-from-linux.md](tools/dfu-install/update-from-linux.md).
  The kernel is written over USB, without the ring gesture. A root file system can be written
  to the other slot over WiFi. When the kernel stays the same, the files that differ can be
  copied over WiFi.
- **What a new root filesystem must get back:** the WiFi configuration and the calibration file
  with the MAC address (kept on the scratch partition and restored at boot), and the settings in
  `/var/lib/j49` and `/var/lib/j49-screen`.

## Use

- **On the device:** turn the ring for the temperature. Click for the menu, turn to a row, click
  to change it or open it.
- **Web page:** open the address of the device, choose "Log in", confirm the code on the device.
  Plain HTTP, for the home network only.
- **Home Assistant:** fill in the broker on the web page; the device then appears by itself.
- **SSH:** `ssh root@<device>`. `journalctl -u bpd` shows what the thermostat does,
  `j49-sleep status` whether and why it is awake.

The screen and the web page speak English or Dutch. The language is chosen once: on the
installer page, or on the thermostat at its first start. The names of the entities in Home
Assistant follow it; their ids are English in every language. There is one theme, the default
one, and a theme of your own is a text file. Languages and themes are plain text files in
`tools/lang` and `tools/themes`: see
[docs/thermostat.md](docs/thermostat.md#languages-locale-and-themes).

## Repository

```
meta-j49/            the Yocto layer: machine nest-j49, kernel and U-Boot patches, image, recipes
kas/                 the build configuration
tools/bpd            backplate daemon and thermostat control
tools/j49-screen     display, ring, sound (the library)
tools/j49-screen-slint  the screen: Slint pages, themes and fonts as files
tools/j49-web        web page
tools/j49-mqtt       MQTT / Home Assistant
tools/j49-sleep      sleep manager
tools/j49-wifi       WiFi setup hotspot
tools/j49-update     updates over the network
tools/j49-dfu        reboot into DFU
tools/j49-ncp        read-only tool for the 802.15.4 radio's bootloader
tools/lang          texts per language (screen and web page)
tools/themes        colours and style
tools/dfu-install    U-Boot, installer, install and update scripts
tools/web-installer  the installer page (WebUSB)
tools/sleep-test     scripts used to test suspend and wake-up
tools/nlclient-mitm  running stock nlclient in a chroot to capture its backplate traffic
docs/                see below
```

## Documentation

| Document | About |
|---|---|
| [docs/install.md](docs/install.md) | Installation guide: install, backup, back to stock |
| [docs/update.md](docs/update.md) | Updates over the network: slots, releases, repositories |
| [docs/thermostat.md](docs/thermostat.md) | Settings and state files, the control loop, the screen, the web page, MQTT topics |
| [docs/home-assistant.md](docs/home-assistant.md) | Entities and dashboard cards |
| [docs/backplate-protocol.md](docs/backplate-protocol.md) | Serial protocol of the backplate, handshake, sensor frames |
| [docs/backplate-heatlink-flow.md](docs/backplate-heatlink-flow.md) | How heat is switched, from stock nlclient and the backplate firmware |
| [docs/sleep-j49.md](docs/sleep-j49.md) | Suspend, the backplate's quiet mode, wake-on-WLAN, the sleep manager |
| [docs/sleep-stock.md](docs/sleep-stock.md) | How the stock firmware sleeps |
| [docs/em357-radio.md](docs/em357-radio.md) | The 802.15.4 radio and its bootloader |
| [docs/flash-layout.md](docs/flash-layout.md) | NAND partitions |
| [docs/modernization-plan.md](docs/modernization-plan.md) | Hardware profile and the original roadmap |
| [docs/hw/](docs/hw) | Notes taken from the stock system: clocks, GPIO, pin mux |
| [CHANGELOG.md](CHANGELOG.md) | Early history of the bring-up (until 23 November 2026); after that the git log |

## Credits and contributing

The way into the thermostat was found by GTVHacker and is kept alive by the cuckoo-nest
project; the full list is in [CREDITS.md](CREDITS.md). How to contribute:
[CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Our own code and documentation: [GPL-3.0-only](LICENSE). Patches for the Linux kernel and U-Boot follow the
licences of those projects (GPL-2.0). See the [disclaimer](DISCLAIMER.md).

## Good to know

- No secrets are in this repository. WiFi and broker credentials live on the device only.
- The full backup of the stock firmware is kept outside git. The five images the installer uses
  are in the repository: the two loaders of the USB boot chain, the service kernel, our kernel
  and our U-Boot ([who made them, licences, sources](tools/web-installer/images-notice.md)).
  The root file system is only a file of a release.
- This is a hobby project on one model of thermostat, with the UK/EU backplate and a Heat
  Link. It switches real heating: read
  [docs/backplate-heatlink-flow.md](docs/backplate-heatlink-flow.md) before trusting it with yours.

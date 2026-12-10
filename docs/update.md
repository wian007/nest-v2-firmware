# Updates over the network (j49-update)

**State (1 December 2026):** updates over the network were done on two thermostats, from the
web page, with `j49-update install`, and from the Updates menu on the thermostat (Settings >
Updates), each time written into the other slot, started as a trial and confirmed by itself.
The newest release is `v2026.11.30`; see "Names of versions" at the end.

**State (28 November 2026): one update was done on a thermostat.** From a build of that evening
(running from `root0`) to the test version `v2026.11.28-pre3`, started from the web page of the
thermostat: downloaded, checked, written into `root1` and read back; the thermostat restarted
into it as a trial and confirmed it two minutes later ("root1 confirmed as the active system").
The language, the thermostat settings and the WiFi network were carried over, and MQTT
connected again. **The fall back was tried there too:** a trial of the other slot was asked for and that system
was kept from confirming itself; it came up as the trial, and at the next restart the
thermostat started the confirmed system again and the record was clean. **A repository of your own with a token
was tried on 29 November 2026:** a private repository on a Gitea server was added next to the
standard one, its release showed in the list with its source, and it was installed from
there. **Not yet tried on a thermostat:** a new system that does not start at all (tested on a
PC), and the watchdog as the cause of the restart. **A trial is confirmed only when the system works** (since 29 November 2026): two minutes
after the start `j49-update confirm` looks whether `bpd`, `j49-screen` and `j49-web` run and
whether WiFi is connected with an address (when the thermostat should be on a network: WiFi
on, a network configured, the setup access point not open). The services get three minutes,
WiFi fifteen, because after a start the WiFi chip can need many minutes
([sleep-j49.md](sleep-j49.md)); `j49-sleep` does not suspend in that time. When it does not
work, the thermostat restarts and the system that was confirmed before starts again. Tried on
a thermostat with a service stopped by hand: not confirmed, restart, the old system ran.
`j49-update confirm --force` confirms without looking. Before that it was
tested on a PC, with the real releases on GitHub and stand-ins for the flash tools.

The thermostat can take a new root file system over WiFi, without USB and without the ring
gesture. Nothing happens by itself: looking for a newer version is off unless the owner
switches it on, and installing is always an order.

## How it works

The flash memory has two places for a system, `root0` and `root1`. An update never touches the
one that runs.

0. Below 3.70 V on the battery `j49-update` does not start (as the stock software: "Update
   waiting for low battery", "%.1f V required"); Settings > Updates then shows BATTERY LOW. On 9
   December an update started at about 3.5 V, the battery fell below 3.45 V while it wrote, and
   the download broke off. While an update runs, `j49-sleep` does not switch the WiFi off.
1. `j49-update` streams the image into the other slot (it is never held in RAM), compares its
   SHA-256 with the one that was announced, and reads the slot back. When either differs, the
   slot is erased again and nothing else changes.
2. What belongs to this thermostat (WiFi networks, settings, SSH keys, and the log of
   `j49-logkeep`, so that `previous-boot` shows the lines before the restart) is copied to the
   `scratch` partition, from where every system takes it at its first start. If `scratch` does
   not mount (after freeing memory it is tried 5 times), the new system is not started.
3. A record in the partition `env1` asks for a **trial** of the new slot. The thermostat
   restarts.
4. `nandio`, the first program the kernel starts, counts the trial down and starts the new
   system. When that system is up for two minutes, `j49-update confirm` (a systemd timer) makes
   it the active one.
5. When the new system does not come up, the watchdog restarts the board. The trial is used up,
   and `nandio` starts the old system again.

The record is one line of text: `J49SLOT1 active=<0|1> try=<0|1|-> left=<n> sum=<crc32>`.
Without a record the kernel command line decides, as before.

## The kernel

The kernel is a separate order, `j49-update kernel [<version>]` (or `kernel <file|address>
<sha256>`). It is not part of `install`: there is one kernel the boot loader looks at, in
`boot0`, so this step has no trial and no fall back.

U-Boot reads `boot0`, and U-Boot and our kernel use different error correction on the flash
memory (U-Boot BCH8, our kernel BCH4, because jffs2 needs spare bytes that BCH8 does not
leave; [flash-layout.md](flash-layout.md)). What our kernel writes there in its own way,
U-Boot reads as errors. So `j49-update` writes the pages raw, with the correction bytes U-Boot
would write: per 512 bytes 13 bytes of BCH (m = 13, t = 8), XORed with a fixed word, at byte 2
of the 64 spare bytes of a page, each followed by one unused byte.

What it does, in this order:

1. The kernel is downloaded to the flash memory (not into memory: the thermostat has too
   little) and its SHA-256 is compared with `SHA256SUMS` of the release. It must be a uImage of
   at most 5 MB.
2. It looks at the kernel that is in `boot0` now: its pages must have exactly the correction
   bytes this program would write. If not, the boot loader of this thermostat is another one,
   and nothing is written.
3. `boot1` gets the kernel first and is read back. When that fails, `boot0` was not touched.
4. `boot0` is erased, written and read back, a second time when the first did not read back
   the same. The new kernel starts at the next restart.

**State (29 November 2026):** done on one thermostat. The correction bytes of a `boot0` that
U-Boot had written were reproduced exactly (2423 pages). The kernel of the test version
`v2026.11.28-pre3` was then written to `boot0` over the network, and the thermostat started
with it.

**Limits:**

- **A power cut while `boot0` is written** (some seconds) leaves a thermostat that does not
  start; it then needs the installer page over USB. The copy in `boot1` is not used by the boot
  loader yet.
- **It needs a kernel in which `boot0` is writable:** the kernels of 29 November 2026 and
  later. A thermostat with an earlier kernel gets the new one over USB once (the installer
  page, or [by hand](../tools/dfu-install/update-from-linux.md)). The order says so and
  writes nothing.
- A release whose system needs a newer kernel cannot say so yet: give the two orders yourself,
  `kernel` first.

## Versions and repositories

A version is a **release of a git repository** (GitHub, or Gitea/Forgejo, which list releases in
the same way). A release that can be installed has two files attached: the root file system
(`*.rootfs.jffs2`) and `SHA256SUMS` with its checksum.

- The firmware carries a list of **standard repositories**: `/usr/share/j49/update-repos`, one
  https address per line. The public image names `github.com/wian007/nest-v2-firmware`; an image
  of your own replaces the file.
- The owner can name **repositories of their own** next to them (any number, each with a token
  when it is not public: a personal access token that can only read). Standard and own are
  used side by side; `standard=off` leaves the standard ones out.
- Every version is shown with the repository it comes from, and whether that is a standard one
  or one of your own. What was installed remembers its repository. When two repositories have a
  version of the same name, `install` wants to be told which (`--from=<address>`); the web page
  always tells.

## Settings and commands

`/var/lib/j49/update` (readable for root only: it can hold a token):

    check=off          # on: look for a newer version once a day
    prerelease=off     # on: count pre-releases too
    standard=on        # off: only the repositories below
    repo=https://git.example.org/me/my-firmware <token>

| Command | What |
|---|---|
| `j49-update status` | version, commit and commit date of what runs, the slot, the repositories |
| `j49-update list` | the versions the repositories offer |
| `j49-update check --now` | the same, and note the newest (the daily timer runs `check`, which does nothing unless `check=on`) |
| `j49-update install` | install the newest version |
| `j49-update install <version> [--from=<repository>]` | install that version (an older one too) |
| `j49-update install <file or https address> <sha256>` | install this image |
| `j49-update repo add <address> [token]` / `repo remove <address>` / `repo reset` | repositories of your own |
| `j49-update confirm` | make the running slot the active one (the timer does this) |
| `j49-update back` | ask for a trial of the other slot as it is: back to the system before the update |

"Newer" means: another name than what runs, and published after this system was built.

The web page has the same under "Updates over the network": what runs now, the daily look on or
off, test versions on or off, the list of versions with a button per version, and the
repositories.

`/run/j49-update.state` holds `installed=`, `commit=`, `latest=`, `newer=`, `checked=`, `busy=`,
`error=`; `/run/j49-update.versions` the list as it was last fetched.

## What it does not do yet

- The image is checked against `SHA256SUMS` of the same release: there is no signature yet, so
  whoever controls the repository controls the update.
- No update entity in Home Assistant yet.
- The kernel is a separate order without a fall back (see "The kernel").

## Names of versions

- A **release** is named after the day it was built: `vYYYY.MM.DD`, a second one that day
  `vYYYY.MM.DD.2`. It is a normal release on GitHub.
- A **test version** is `vYYYY.MM.DD-preN` and is marked as a pre-release on GitHub.

`j49-update` does not read the name: what makes a version a test version is the pre-release mark
of the release (the field `prerelease` of the GitHub or Gitea API). Test versions are offered
only with `prerelease=on` in `/var/lib/j49/update` (Test versions in Settings > Updates on the
thermostat, or on its web page). A version is newer when its name differs from what runs and it
was published after this system was built.

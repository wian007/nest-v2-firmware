# Make a skin: your own screen in Slint

There are three ways to change how the screen of the thermostat looks. Take the simplest one that
does what you want:

| | What you can change | What you need |
|---|---|---|
| **Theme** ([themes.md](themes.md)) | colours, style, fonts, the thickness of the dial | the theme maker in a browser |
| **Components** ([themes.md](themes.md#your-own-dial-components)) | the whole dial: texts, bars, arcs, icons, each where you want it, with values of the thermostat | the theme maker in a browser |
| **Skin** (this page) | everything that Slint can draw, on every page: the dial, the menu, the settings, the start screen, the WiFi page | a GitHub account (or a PC with Rust) |

A skin is the screen program of the thermostat (`j49-screen`) built with Slint pages of your own.
It is compiled like the built-in screen, so it is as fast. You write `.slint` files; a build
turns them into one program file; you upload that file on the web page of the thermostat.

## What a skin is made of

The pages of the screen are the files in `tools/j49-screen-slint/ui/`:

| File | Page |
|---|---|
| `screen.slint` | the window: which page is shown |
| `dial.slint` | the dial (the home screen) |
| `list.slint` | the menu, the settings, the status |
| `confirm.slint` | the question when a browser logs in |
| `wifi.slint` | the WiFi setup page with the QR code |
| `splash.slint` | the start screen |
| `lang.slint` | the language question at the first start |
| `theme.slint` | the colours and fonts of the theme (`Theme`), shared by all pages |

A skin is a folder with only the files it changes, under the same names. At the build its files
are laid over a copy of `ui/`. `skins/example/` has one file, `dial.slint`, with the clock at the
top and a larger target.

**What a file must keep.** The program fills the pages through their structs and properties.
Keep those names and types; change everything else:

- `dial.slint`: the structs `DialInfo` and `FaceItem`, and the properties of `DialFace`
  (`d`, `disc`, `capture`, `custom`, `items`). The fields of `DialInfo` are what the program
  gives: `target`, `room`, `has-room`, `heat-mode`, `heating`, `state`, `state-color`,
  `track-color`, `flame`, `touched`, `whole`, `rest`, `off-text`, `room-text`, `now-text`,
  `next-text`, `busy`, `dots`, `clock`, `wifi-link`, `wifi-bars`.
- `list.slint`: `RowData`, `ListInfo` and the property `d` of `ListFace`. The other pages the same
  way: their `...Info` struct and `d`.
- `screen.slint`: the component `Screen` with its properties.
- `theme.slint`: the global `Theme` with its properties (the program sets them from the theme).

You may add elements, components, properties with a default, images (`@image-url("...")` of a
file in your skin folder: it is built into the program) and animations. Keep in mind that the
thermostat draws in software on a slow processor: large gradients and shapes that cover the
whole screen are expensive when they change (see the notes in `dial.slint`).

**The ring** of the dial (the track, the value and the knob) is drawn by the program over the page
(`ring.rs`), for speed. A skin keeps it as it is; for a dial without the ring, use components in
a theme (no `item=ring`).

## Build a skin

### With GitHub (no Rust on your PC)

1. Fork <https://github.com/wian007/nest-v2-firmware> on GitHub.
2. In your fork, make a folder `skins/<name>/` (letters, digits and `-`) and put your `.slint`
   files in it. Start by copying a file from `tools/j49-screen-slint/ui/`.
3. Commit. The workflow **Build a skin** (`.github/workflows/skin.yml`) starts by itself when a
   file under `skins/` changes; you can also start it under Actions > Build a skin > Run
   workflow, with the name of the folder. Allow workflows in your fork first (the Actions tab).
4. When it is done (some minutes), download the artifact `j49-screen-skins` of the run
   and unpack it. `<name>/j49-screen` is your skin.

A build that fails shows the error of the Slint compiler in the log of the step "Build", with the
file and the line.

### On a PC

With the Nix shell of the repository:

    cd tools/j49-screen-slint
    nix develop ../.. -c env J49_SKIN=$PWD/../../skins/<name> cargo build --release
    # the skin: target/armv7-unknown-linux-musleabihf/release/j49-screen-slint

Without Nix, with `rustup` (as the workflow does):

    rustup target add armv7-unknown-linux-musleabihf
    mkdir -p /tmp/emptylib && ar rcs /tmp/emptylib/libdl.a
    cd tools/j49-screen-slint
    J49_SKIN=$PWD/../../skins/<name> \
    CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld \
    RUSTFLAGS="-C linker-flavor=ld.lld -C link-self-contained=yes -C target-feature=+crt-static -L /tmp/emptylib" \
        cargo build --release --target armv7-unknown-linux-musleabihf

To look at a page on the PC before you build for the thermostat, build for the PC
(`--target x86_64-unknown-linux-gnu`) and draw one page into a file, as in
[themes.md, "Try it on a PC"](themes.md#try-it-on-a-pc).

## Install a skin

- **On the web page of the thermostat:** Device > Own screen program > **Upload**, and choose the
  file `j49-screen`. The thermostat checks that it is a program for this board and that it was
  built for this system, keeps it in `/var/lib/j49/skin/`, and starts the screen again with it.
- **By hand:** copy the file to `/var/lib/j49/skin/j49-screen`, make it executable, write the
  output of `j49-screen --skin-api` of the skin into `/var/lib/j49/skin/api`, and run
  `systemctl restart j49-screen`.

**Remove** on the web page (or `rm -r /var/lib/j49/skin`) goes back to the built-in screen.

## Safety and updates

- The screen is started by `/usr/libexec/j49-screen-start`. It starts the skin only when the skin
  was built for the same **skin interface** as the system (`j49-screen --skin-api`; a number that
  goes up when the program and the rest of the system start to talk in another way). Otherwise
  it starts the built-in screen.
- A skin that stops three times within two minutes is left alone until the next start of the
  thermostat: the built-in screen runs. Tried on a thermostat on 30 November 2026.
- The heating does not depend on the screen: `bpd` controls it, also when the screen program is
  gone.
- After an update of the system the skin stays. When the skin interface went up with the update,
  the web page says that the skin is "built for another version": build it again from the new
  version (in your fork: bring it up to date, and the workflow builds again).

A skin is the screen program with your pages, but also with the code of the version you built
it from: build it from the same version as the system on the thermostat, so the two fit.

## When the program changes

A skin replaces whole `.slint` files. The structs in them that the program fills (`DialInfo`,
`FaceItem`, `RowData`, ...) must keep every field of the program's own copy in
`tools/j49-screen-slint/ui/`: a field that is missing stops the build ("struct ... has no field
named ..."). When a new version adds fields, add them to your copy too; you may leave them
unused. (Seen 6 December 2026: the example skin lacked the fields for mode auto and battery
saving.)

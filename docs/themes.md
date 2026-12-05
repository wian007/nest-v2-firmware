# Make your own theme

A theme is one text file. It gives the colours, the shape (soft or flat), the thickness of the
dial, the word on the start screen and the two fonts of the screen. You can make one in ten
minutes, without a thermostat.

## With the theme maker (the easy way)

The theme maker is a web page: <https://wian007.github.io/nest-v2-firmware/theme.html>.

1. Open the page in a browser on a computer or a phone. Nothing is installed; nothing is sent
   anywhere.
2. Give the theme a name (letters and digits, 16 at most). It is shown on the web page of the
   thermostat, and the file is named after it.
3. Change the colours, the style, the thickness of the dial, the text of the start screen and the
   fonts. The screen on the left changes at once. It is the screen program of the thermostat
   itself, built for the browser (`tools/j49-theme-preview`): what you see is what the
   thermostat draws. The buttons under it show the other pages (heating, at temperature, off,
   the menu, the settings, the start screen); a click on a small screen does the same.
4. Click **Save the theme file**. The browser saves `<name>.theme`, for example `ocean.theme`.
5. Put it on a thermostat (next section).

**Dial layout** builds the dial from components of your own (see "Your own dial" below):
start from the standard dial as components or from one big number, add texts, bars, icons and
more, and set their content, place, size, colours and when they are shown. Drag a component in
the preview to move it; a click selects it. The arrows change the order (later is on top).

The page keeps what you are making in the browser, so a reload does not lose it. **Open a theme
file** loads a `.theme` file to change it further, also one made by hand. **Start again from the
default** goes back to the default theme.

The theme maker offers the two fonts that come with the thermostat (Sora and Outfit). For a font
of your own, see "Fonts" below.

## Put a theme on a thermostat

A thermostat has one theme: the one chosen at the install, or the default. It is not chosen on
the thermostat itself. To give it another one:

- **At the install** (the installer page, step 7): under "Theme of the screen", click **Choose a
  theme file** and choose your `.theme` file. The thermostat starts with it.
- **On the web page of the thermostat**: Device > Theme > **Upload**, and choose the file.
  **Default** goes back to the default theme.
- **From the theme maker**: fill in the address of the thermostat and click **Send to my
  thermostat**. The web page of the thermostat opens with the theme in its address; log in there
  and confirm. (The theme maker is a page on https and may not talk to a device on your home
  network itself; it can only open that page.)

Each way writes the theme into `/var/lib/j49/themes/` (the one before is removed) and chooses it
with `theme=` in `/var/lib/j49/ui`; the screen changes within seconds, without a restart.

## By hand

1. Copy the theme `tools/themes/default.theme` to a new name, for example
   `my-theme.theme`. The name has letters, digits, `-` and `_` only.
2. Change the colours. A colour is six hex digits, `RRGGBB`, without `#`.
3. Put the file on the thermostat as above. (By hand: copy it to `/var/lib/j49/themes/` and
   write `theme=<file name without .theme>` into `/var/lib/j49/ui`.)

You only write what is different from the default theme. A key that is missing keeps the value
of `default.theme`, with three exceptions: a theme is **flat unless it says `style=soft`**, and
without `bg2` or `accent2` there is no fade. (The theme maker always writes every key.)

## Your own dial: components

A theme can replace the dial with components of its own: texts, boxes, bars, arcs, icons, a
raised disc and the ring, each where you want it, with its own size and colours, and with a
value of the thermostat as its content. One line is one component; they are drawn in the order
of the lines. A theme with at least one `item=` line has no built-in dial any more.

    item=ring r=154
    item=text x=0 y=102 w=320 size=96 font=display color=strong value={target_whole} show={heat_mode}
    item=icon icon=flame x=153 y=64 size=16 color=heat show={heating}
    item=bar x=186 y=234 w=40 h=5 value={humidity} color=info color2=surface2

`tools/themes/examples/big.theme` is a whole example. Open it in the theme maker to see it.

**Components** (the screen is 320 x 320 pixels, (0, 0) at the top left):

| Component | What | Keys |
|---|---|---|
| `text` | a text, from a template | `x y w size font align color value` |
| `box` | a rectangle (`radius` for round corners, a circle when it is half the size) | `x y w h radius color border color2` |
| `bar` | a bar that fills from the left with a value | `x y w h radius value min max color color2` |
| `arc` | an arc around the centre (160, 160), filled with a value | `r w from to value min max color color2` |
| `icon` | `icon=flame`, `icon=drop`, `icon=wifi` (its bars follow the signal) or `icon=battery` (a battery with a warning triangle over its left end, 33 x 18; for `show={saving}`. Without it the system shows the same icon left of the WiFi icon on every face while battery saving is on) | `x y size color color2` |
| `disc` | the raised disc of the soft style (flat: a plain disc) | `x y r` |
| `ring` | the ring of the dial with its knob; the ring turns the target as always | `r` (outer radius, 152 by default) |
| `roomtick` | the tick of the room temperature on the ring | `r w color` |

**Keys:**

- `x`, `y`: the top left corner. `w`, `h`: width and height. A `text` without `w` is as wide as
  its text; with `w`, `align=left|center|right` places it in that width.
- `size`: the font size of a text, the size of an icon. `font=display` takes the font of the
  numbers, otherwise the text font.
- `color`, `color2`: a colour key of the theme (`accent`, `heat`, `info`, `dim`, ...), `state`
  (the colour of what the heating does), `track` (the colour of the ring now), or `RRGGBB`.
  `color2` is the empty part of a bar or an arc, the border of a box, the unlit bars of the WiFi
  icon.
- `value`: a text with variables in braces: `value="{room} NOW"`. For a bar or an arc the
  value is a number between `min` and `max` (0 and 100 unless you say otherwise). Put a value
  with spaces in double quotes.
- `show`: the component is there only while a variable is true: `show={heating}`;
  `show=!heat_mode` for the other way round.
- `from`, `to`: the angles of an arc, 0 straight down and growing clockwise; the ring of the dial
  runs from 45 to 315.

**Variables:**

| Variable | What |
|---|---|
| `{target}` | the target temperature (21.5); `{target_whole}` and `{target_rest}` are the two parts (21 and .5) |
| `{room}` | the room temperature (19.4, or -- without a sensor) |
| `{humidity}` | the humidity in % |
| `{state}` | what the heating does (HEATING, IDLE, OFF, ...), with the colour `state` |
| `{mode}` | HEAT or OFF |
| `{heating}`, `{heat_mode}`, `{away}`, `{schedule}`, `{touched}` | true or false: the heating runs, the mode is heat, away is on, the schedule is on, the target was just changed |
| `{next}` | the next step of the schedule, or what is going on (HOTSPOT OPENS, UPDATING) |
| `{busy}`, `{dots}` | true while something is going on; the growing dots for it |
| `{clock}`, `{date}` | the time and the date |
| `{wifi}`, `{wifi_bars}` | true with a network; the signal 0 to 3 |
| `{battery}` | the battery voltage |
| `{off_text}`, `{now}` | the word for off; NOW and the humidity, as on the built-in dial |
| `{one_target}` | true while the mode has one target (heat or cool): show `{target}` then, and `{heat_to}`/`{cool_to}` with `{auto}` |
| `{cool_mode}`, `{cooling}` | true while the mode is cool (`{target}` is then the cool target); true while it cools (or, with cooling over MQTT, would cool) |
| `{heat_label}`, `{cool_label}` | the words for heat and cool (HEAT, COOL), for under the two targets of mode auto |
| `{saving}`, `{long_sleep}` | true while battery saving is on (the saving mode or the long sleep); true while the long sleep is on |
| `{auto}`, `{heat_to}`, `{cool_to}` | mode auto: true while it is on; heat below `{heat_to}`, cool above `{cool_to}` (`{target}` is then the heat target) |

**More than one face in a theme:** `item=` lines before any `face=` line are the face of the
theme; a line `face=<name>` starts another face with that name, and the `item=` lines after it
belong to it. On the thermostat, Settings > **Dial** goes through the faces of the theme and the
built-in dial (STANDARD), which then uses the colours and fonts of the theme. The choice is kept as
`face=` in `/var/lib/j49-screen/settings`. A theme without `item=` lines has only STANDARD. (The
theme maker shows and edits the first face only.)

**Mode auto in a face** (as the presets of the theme maker do it): show the one target with
`show={one_target}` instead of `show={heat_mode}`, and add the two targets side by side for mode
auto, for example:

    item=text x=10 y=112 w=145 size=56 font=display color=heat align=right value={heat_to} show={auto}
    item=text x=10 y=176 w=145 size=12 color=heat align=right value={heat_label} show={auto}
    item=text x=165 y=112 w=145 size=56 font=display color=info align=left value={cool_to} show={auto}
    item=text x=165 y=176 w=145 size=12 color=info align=left value={cool_label} show={auto}

The ring of a face (`item=ring`) fills from the left while heating and from the right while
cooling, with two knobs in mode auto, as on the built-in dial.

Texts that never change (no variable, no `show`) are drawn once into the background of the dial;
the others are drawn again when their value changes. Keep large texts that change few: a large
number is the most work for the thermostat (about 50 ms for a new value).

The other pages (the menu, the settings, the status) keep their layout and take the colours of
the theme. For a layout of those, or for anything the components cannot do, make a skin of your
own in Slint (`docs/skins.md`).

## The keys

| Key | What |
|---|---|
| `name` | The name that is shown (capitals). |
| `item` | A component of a dial of your own: see "Your own dial" above. |
| `bg` | The background. |
| `surface`, `surface2` | Rows of a list, the row under the cursor, the empty part of the dial. |
| `line` | Thin lines and empty tracks. |
| `dim`, `text`, `strong` | Weak, normal and strong text. |
| `accent` | Titles, the cursor, the dial when the heating is not on. |
| `heat` | The dial and the status line while the heating is on. |
| `ok`, `error` | Good and bad (WiFi, answers). |
| `info` | The room temperature. |
| `dial` | The thickness of the dial in pixels (4 to 40; the theme maker offers 6 to 30). |
| `bg2` | The colour at the bottom of the background. The background fades from `bg` to `bg2`. Without `bg2` there is no fade. |
| `accent2` | The second colour of the accent: the round button of the cursor and the buttons fade from `accent` to `accent2`. Without it there is no fade. |
| `style` | `flat` (when the key is missing) or `soft`: rounded rows and buttons, a raised disc in the dial, the cursor as a pressed-in row. `default.theme` is soft. |
| `splash_text` | The word on the start screen (8 characters at most). |
| `font_display` | The font of the numbers and the clock: a file in `fonts/`. |
| `font_text` | The font of everything else: a file in `fonts/`. |
| `web_font` | The font of the web page: a CSS `font-family` list. The browser must have it. |

## Fonts

Twenty-eight fonts can be chosen, all from Google Fonts under the SIL Open Font License. Only
two are in the system of the thermostat (Sora and Outfit, in `/usr/share/j49/themes/fonts/`);
the others are on the site of the theme maker (`fonts/`, the list `fonts.txt`), and only the
fonts a theme names go to the thermostat, with the theme, into `/var/lib/j49/themes/fonts/`:
the installer page writes them in step 7, and the web page of the thermostat fetches them from
the site (so the browser needs the internet; the thermostat does not) when a theme is uploaded
or sent from the theme maker. Fonts the new theme does not name are removed. The theme maker
offers them all, and its preview loads a font when you choose it:

- for the numbers: Orbitron, Rajdhani, Oswald, Bebas Neue, Teko, Chakra Petch, Space Grotesk,
  Exo 2, Share Tech Mono, Barlow Condensed, Sora (digits only);
- for text: Inter, Manrope, Poppins, Quicksand, Nunito, Lexend, Comfortaa, Montserrat, Outfit;
- artistic: Cabin Sketch (sketched letters), Architects Daughter and Patrick Hand (pencil),
  Dancing Script, Great Vibes and Parisienne (fountain pen), Caveat and Gochi Hand (handwriting).
  The pen fonts are beautiful for the numbers; small text in capitals (the screen's texts are)
  is harder to read in them.

Each is one weight and cut down to Latin with its accents (15 to 60 kB; Cabin Sketch 250 kB).
`tools/themes/fonts/make-fonts.py` makes them from Google Fonts; add a line there for another one.
A font of your own goes as below.

A font is a TrueType file (`.ttf`) in the folder `fonts/` next to the themes:
`/var/lib/j49/themes/fonts/` for your own, `/usr/share/j49/themes/fonts/` for the installed ones.
Name the file in the theme, for example `font_display=orbitron.ttf`.

- **One weight per file.** If you want the bold look, use the bold file of the family.
- **Keep the file small.** It is read from the flash of the thermostat, and the room is limited.
  The numbers font needs only `0-9 . , : - % +`, a space and the degree sign (3 kB for
  Sora). The text font needs the letters of the languages you use (40 kB for Latin).
- **Cut a font down** with `pyftsubset` (from `fonttools`):

      pyftsubset MyFont.ttf --unicodes='U+0020-007E,U+00A0-017F' \
          --no-hinting --desubroutinize --output-file=myfont.ttf

  For a variable font, first fix a weight: `fonttools varLib.instancer MyFont[wght].ttf
  wght=600 -o MyFont-SemiBold.ttf`.
- **Mind the licence** of the font. Google Fonts has many under the SIL Open Font License, which
  allows this. `tools/themes/fonts/LICENSES.md` lists the fonts that are here.
- A font that is missing is not an error: the screen uses the built-in pair (Sora and Outfit).

Text on the screen is in capitals because the texts of a language (`tools/lang/*.txt`) are. Your
text font only needs the glyphs that those texts use.

## Try it on a PC

The theme maker (above) is the quickest way to see a theme. Without a browser:

The program is a normal Rust program. It draws one page into a file when you ask for it:

    cd tools/j49-screen-slint
    truncate -s 409600 /tmp/screen.raw
    J49_DATA=$PWD/.. J49_THEME=my-theme J49_DEMO=1 \
        cargo run --release -- --once --screen home --fb /tmp/screen.raw

`J49_DATA` is the `tools` folder (it holds `themes/` and `lang/`), `J49_THEME` the name of your
theme, `J49_LANG` the language. `--screen` is `home`, `menu`, `status`, `settings`, `wifi` or
`splash`. The file is the picture as 320 x 320 pixels of four bytes each (blue, green, red, one
unused byte); `ffmpeg -f rawvideo -pixel_format bgr0 -video_size 320x320 -i /tmp/screen.raw
screen.png` turns it into a PNG.

## Play with the look

`tools/j49-screen-slint/ui/play.slint` shows the dial and a menu next to sliders for the colours,
the thickness of the dial and the two fonts. It does not run on the thermostat.

- With the Slint viewer: `slint-viewer ui/play.slint --component Play --auto-reload`. The window
  follows each save of the file.
- Or open the file in Visual Studio Code with the Slint extension (live preview), or paste it in
  <https://slint.dev/editor>.

When you like the look, write the colours into your `.theme` file. (The sliders do not save.)

## More than colours

The colours, the dial and the fonts are in the theme. The layout (where the text is, the shapes)
is in `tools/j49-screen-slint/ui/*.slint`, one file per page. To change it, edit those files and
build the program; see the README. A page of your own is a new skin: `docs/thermostat.md`
describes the `Skin` interface.

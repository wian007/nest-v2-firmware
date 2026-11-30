# Make your own theme

A theme is one text file. It gives the colours, the shape (soft or flat), the thickness of the
dial, the word on the start screen and the two fonts of the screen. You can make one in ten
minutes, without a thermostat.

## With the theme maker (the easy way)

The theme maker is a web page: <https://wian007.github.io/nest-v2-firmware/theme.html>.

1. Open the page in a browser on a computer or a phone. Nothing is installed; nothing is sent
   anywhere.
2. Give the theme a name (letters and digits, 16 at most). It is shown on the thermostat under
   Settings > Theme.
3. Change the colours, the style, the thickness of the dial, the text of the start screen and the
   fonts. The screen on the left changes at once. It is the screen program of the thermostat
   itself, built for the browser (`tools/j49-theme-preview`): what you see is what the
   thermostat draws. The buttons under it show the other pages (heating, at temperature, off,
   the menu, the settings, the start screen); a click on a small screen does the same.
4. Click **Save the theme file**. The browser saves `<name>.theme`, for example `ocean.theme`.
5. Put it on a thermostat (next section).

The page keeps what you are making in the browser, so a reload does not lose it. **Open a theme
file** loads a `.theme` file to change it further, also one made by hand. **Start again from the
default** goes back to the default theme.

The theme maker offers the two fonts that come with the thermostat (Sora and Outfit). For a font
of your own, see "Fonts" below.

## Put a theme on a thermostat

- **At the install** (the installer page, step 7): under "Theme of the screen", click **Choose a
  theme file** and choose your `.theme` file. The thermostat starts with it. It is written into
  `/var/lib/j49/themes/` and chosen with `theme=` in `/var/lib/j49/ui`.
- **On a thermostat that runs already**: copy the file to `/var/lib/j49/themes/` (for example
  `scp ocean.theme root@<address>:/var/lib/j49/themes/`) and choose it under Settings > Theme on
  the device.

Under Settings > Theme you can always go back to the default theme.

## By hand

1. Copy the theme `tools/themes/default.theme` to a new name, for example
   `my-theme.theme`. The name has letters, digits, `-` and `_` only.
2. Change the colours. A colour is six hex digits, `RRGGBB`, without `#`.
3. Put the file on the thermostat as above.

You only write what is different from the default theme. A key that is missing keeps the value
of `default.theme`, with three exceptions: a theme is **flat unless it says `style=soft`**, and
without `bg2` or `accent2` there is no fade. (The theme maker always writes every key.)

## The keys

| Key | What |
|---|---|
| `name` | The name that is shown (capitals). |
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

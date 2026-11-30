SUMMARY = "Thermostat screen for the Nest J49 round panel"
DESCRIPTION = "Draws the thermostat on the 320x320 panel (/dev/fb0) with Slint: a dial with the target \
temperature, the room temperature and what the heating does; a menu for mode, schedule, away, \
status and settings; the login question of the web page; the WiFi setup page. Colours and the two \
fonts come from a theme (tools/themes). The program is tools/j49-screen (ring, sleep, control FIFO, \
web login) with the skin tools/j49-screen-slint, which draws the pages."
HOMEPAGE = "https://github.com/wian007/nest-v2-firmware"
LICENSE = "GPL-3.0-only"
LIC_FILES_CHKSUM = "file://${COMMON_LICENSE_DIR}/GPL-3.0-only;md5=c79ff39f19dfec6d293b95dea7b07891"

inherit cargo systemd

# Only the sources cargo needs from tools/ (not the local target/ dirs). The crates the build uses
# are in j49-screen-crates.inc (tools/release/gen-crates.py makes it from Cargo.lock).
# Layout under ${UNPACKDIR} as in the repository: the skin's Cargo.toml has a path dependency on
# ../j49-screen and the sources include files from ../themes and ../lang.
FILESEXTRAPATHS:prepend := "${THISDIR}/../../../tools:${THISDIR}/files:"
SRC_URI = "file://j49-screen/Cargo.toml \
           file://j49-screen/src/lib.rs \
           file://j49-screen-slint/Cargo.toml \
           file://j49-screen-slint/Cargo.lock \
           file://j49-screen-slint/build.rs \
           file://j49-screen-slint/src/main.rs \
           file://j49-screen-slint/src/ring.rs \
           file://j49-screen-slint/src/face.rs \
           file://j49-screen-slint/src/logo.bin \
           file://j49-screen-slint/src/flag-en.rgba \
           file://j49-screen-slint/src/flag-nl.rgba \
           file://j49-screen-slint/ui/screen.slint \
           file://j49-screen-slint/ui/theme.slint \
           file://j49-screen-slint/ui/dial.slint \
           file://j49-screen-slint/ui/list.slint \
           file://j49-screen-slint/ui/confirm.slint \
           file://j49-screen-slint/ui/wifi.slint \
           file://j49-screen-slint/ui/splash.slint \
           file://j49-screen-slint/ui/lang.slint \
           file://lang/en.txt \
           file://lang/nl.txt \
           file://themes/default.theme \
           file://themes/fonts/default.font \
           file://themes/fonts/sora.ttf \
           file://themes/fonts/outfit.ttf \
           file://j49-screen.service \
           file://j49-screen-start \
           "
require j49-screen-crates.inc

S = "${UNPACKDIR}/j49-screen-slint"

COMPATIBLE_MACHINE = "nest-j49"

SYSTEMD_SERVICE:${PN} = "j49-screen.service"
SYSTEMD_AUTO_ENABLE = "enable"

do_install:append() {
	install -d ${D}${systemd_system_unitdir}
	install -m 0644 ${UNPACKDIR}/j49-screen.service ${D}${systemd_system_unitdir}/
	# texts per language and themes, also read by j49-web and j49-mqtt
	install -d ${D}${datadir}/j49/lang ${D}${datadir}/j49/themes
	install -m 0644 ${UNPACKDIR}/lang/*.txt ${D}${datadir}/j49/lang/
	install -m 0644 ${UNPACKDIR}/themes/*.theme ${D}${datadir}/j49/themes/
	# the fonts a theme names (font_display=, font_text=): TrueType files, read at run time
	install -d ${D}${datadir}/j49/themes/fonts
	# only the two built-in fonts: the other fonts of the themes come with the theme that names
	# them (/var/lib/j49/themes/fonts, written by the installer page or the web page)
	install -m 0644 ${UNPACKDIR}/themes/fonts/sora.ttf ${UNPACKDIR}/themes/fonts/outfit.ttf ${D}${datadir}/j49/themes/fonts/
	# the program of the image is the Slint skin
	mv ${D}${bindir}/j49-screen-slint ${D}${bindir}/j49-screen
	# starts the owner's skin when there is one that fits (docs/skins.md), else j49-screen
	install -d ${D}${libexecdir}
	install -m 0755 ${UNPACKDIR}/j49-screen-start ${D}${libexecdir}/
}

FILES:${PN} += "${datadir}/j49"

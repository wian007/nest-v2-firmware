#!/usr/bin/env bash
# Put the installer page together as a static site: the page, its texts and, with --images, the image files with a manifest of checksums.
#
# Usage: build-site.sh <output directory> [--images]
#
# Serve the directory over https, or locally (WebUSB works on http://localhost):
#   python3 -m http.server 8049 -d <output directory>     then open http://localhost:8049/
#
# Without --images the page asks the user to choose each file. With it the page loads them by
# itself, and images/NOTICE.md says who made each file, its licence and where its source is.
# J49_SKIP="<roles>" leaves files out (the page then asks for those). The files are taken from
# where the build scripts put them:
#   x-load.bin, u-boot.bin      tools/dfu-install/nest-dfu/        (see its README)
#   nest-service-uImage         tools/dfu-install/payload/         (installer/build-service-kernel.sh)
#   u-boot-nest-j49.uimg        tools/dfu-install/uboot/out/       (uboot/build.sh)
#   uImage-j49-a                tools/dfu-install/installer/out/   (installer/build.sh)
#   the root file system        J49_ROOTFS=<file .jffs2>, or the newest in build/tmp/deploy
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:?usage: build-site.sh <output directory> [--images]}"
mkdir -p "$OUT/js" "$OUT/lang"
cp "$HERE/index.html" "$OUT/"
cp "$HERE"/js/*.js "$OUT/js/"
cp "$HERE"/lang/*.txt "$OUT/lang/"
# the theme maker: its page, the preview (tools/j49-theme-preview/build.sh) and the default theme
cp "$HERE/theme.html" "$OUT/"
mkdir -p "$OUT/preview" "$OUT/themes"
cp "$HERE"/preview/* "$OUT/preview/"
cp "$HERE/../themes/default.theme" "$OUT/themes/"
# the fonts a theme can name (tools/themes/fonts/make-fonts.py), loaded by the preview when chosen
mkdir -p "$OUT/fonts"
cp "$HERE"/../themes/fonts/*.ttf "$HERE/../themes/fonts/fonts.txt" "$OUT/fonts/"
if [ "${2:-}" = "--images" ]; then
    D="$HERE/../dfu-install"
    ROOTFS="${J49_ROOTFS:-$(ls -1t "$HERE"/../../build/tmp/deploy/images/nest-j49/*.rootfs.jffs2 2>/dev/null | head -n 1 || true)}"
    SKIP=" ${J49_SKIP:-} "          # roles to leave out, e.g. J49_SKIP="rootfs installer kernel uboot"
    rm -rf "$OUT/images"; mkdir -p "$OUT/images"
    {
        echo "{"
        sep=""
        for pair in "xload:$D/nest-dfu/x-load.bin" "ubootram:$D/nest-dfu/u-boot.bin" "service:$D/payload/nest-service-uImage" \
                    "uboot:$D/uboot/out/u-boot-nest-j49.uimg" \
                    "kernel:$D/installer/out/uImage-j49-a" "rootfs:$ROOTFS"; do
            role="${pair%%:*}"; src="${pair#*:}"
            case "$SKIP" in *" $role "*) echo "left out: $role" >&2; continue;; esac
            [ -f "$src" ] || { echo "missing for $role: $src" >&2; exit 1; }
            name="$(basename "$src")"
            cp -L "$src" "$OUT/images/$name"
            printf '%s  "%s": {"file": "%s", "size": %s, "sha256": "%s"}' "$sep" "$role" "$name" "$(stat -L -c %s "$src")" "$(sha256sum "$src" | cut -d' ' -f1)"
            sep=$',\n'
        done
        printf '\n}\n'
    } > "$OUT/images/manifest.json"
    # The page shows the text of the release these images belong to: J49_RELEASE=<tag> names it.
    if [ -n "${J49_RELEASE:-}" ]; then
        printf '{"repo": "%s", "tag": "%s"}\n' "${J49_REPO:-wian007/nest-v2-firmware}" "$J49_RELEASE" > "$OUT/images/release.json"
    fi
    # Who made what, under which licence, and where the source is: it goes with the files.
    {
        cat "$HERE/images-notice.md"
        printf '\n## The files here\n\n| File | Size | sha256 |\n|---|---|---|\n'
        for f in "$OUT"/images/*; do
            case "$f" in *manifest.json|*NOTICE.md) continue;; esac
            printf '| `%s` | %s | `%s` |\n' "$(basename "$f")" "$(stat -c %s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"
        done
    } > "$OUT/images/NOTICE.md"
    echo "images: $(du -sh "$OUT/images" | cut -f1)"
fi
echo "site in $OUT"

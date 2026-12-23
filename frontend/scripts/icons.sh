#!/bin/sh
# Draws the other icons in public/ from favicon.svg. Needs rsvg-convert and ImageMagick.
set -eu
cd "$(dirname "$0")/../public"

draw() { # $1 size, $2 file
    rsvg-convert -w "$1" -h "$1" -o "$2" favicon.svg
}
draw 192 icon-192.png
draw 512 icon-512.png
# iOS rounds the corners itself.
sed 's/ rx="7"//' favicon.svg | rsvg-convert -w 180 -h 180 -o apple-touch-icon.png

draw 16 favicon-16.png
draw 32 favicon-32.png
draw 48 favicon-48.png
convert favicon-16.png favicon-32.png favicon-48.png favicon.ico
rm favicon-16.png favicon-32.png favicon-48.png

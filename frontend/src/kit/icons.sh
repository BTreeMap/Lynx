#!/bin/sh
# Every icon and manifest in public/, from icon/mark.svg and title in index.html.
# Needs rsvg-convert, ImageMagick.
set -eu
cd "$(dirname "$0")/../.."
mark=$(cat icon/mark.svg)
name=$(sed -n 's:.*<title>\(.*\)</title>.*:\1:p' index.html)

svg() { # $1 corner radius, $2 scale around centre. Tile cuts mark that reaches past it.
    printf '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><clipPath id="tile"><rect width="32" height="32" rx="%s"/></clipPath><g clip-path="url(#tile)"><path d="M0 0h32v32H0z"/><g transform="translate(16 16) scale(%s) translate(-16 -16)">%s</g></g></svg>\n' "$1" "$2" "$mark"
}
png() { # $1 corner radius, $2 scale, $3 size, $4 name
    svg "$1" "$2" | rsvg-convert -w "$3" -h "$3" -o "public/$4.png"
}

svg 7 1 > public/favicon.svg
png 7 1 192 icon-192
png 7 1 512 icon-512
# Phone cuts its own shape: black to every edge. No Android shape cuts centre circle, 80 % wide.
png 0 0.9 180 apple-touch-icon
png 0 0.78 512 icon-maskable-512
# Safari before 26 shows no SVG icon.
png 7 1 16 favicon-16
png 7 1 32 favicon-32
convert public/favicon-16.png public/favicon-32.png public/favicon.ico
rm public/favicon-16.png public/favicon-32.png

cat > public/manifest.webmanifest <<END
{
    "name": "$name",
    "short_name": "$name",
    "start_url": "/",
    "display": "standalone",
    "background_color": "#f0eeea",
    "theme_color": "#f0eeea",
    "icons": [
        { "src": "/favicon.svg", "sizes": "any", "type": "image/svg+xml" },
        { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
        { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png" },
        { "src": "/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
    ]
}
END

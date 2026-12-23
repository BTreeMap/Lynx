# The kit

The look and the small controls that Lynx, Serval and Eider share. The folder is the same in all three, file for file. A component that only one app needs belongs to that app.

It has three layers, and each works without the one above it.

1. `kit.css` is plain CSS. A page without React can use it, also under a content policy that forbids inline styles.
2. `tone.ts` turns any string into colours. `words.ts` shortens IDs and dates.
3. The `.tsx` files are thin React components over the classes in `kit.css`. They need React and `lucide-react`, and know no router, no server and no app.

## Principles

- **Black and white belong to the icon.** Everything else is warm paper and ink. Colour marks a state.
- **Names have a voice.** A serif for what the user named, the system's own face for the rest. No font is downloaded.
- **One clear next step.** A screen has one `main` button. Others have a thin ring, and the rest go under `Menu`.
- **A picture before a word.** Prefer a tile, a chart or an icon to a sentence.
- **Close means related.** 8 px inside a thing, 16 px between things, 48 px between groups. `.line`, `.group` and `.page` hold these three distances, so a screen needs no margins of its own.
- **Weight rests in the middle.** `Gate` centres icon, name and button by weight.
- **Someone is home.** The animal sleeps on locked and empty screens, and wakes when you reach for the button.

## Colours from a string

`tone(id)` gives one of eight tones, and `tones(id, n)` gives up to eight that never repeat. The first tone stays the same however many you ask for. `data-tone` on an element sets `--hue` and `--step`, and the theme in `kit.css` sets how light and how strong the colour is.

Pass what identifies the thing: the full UUID of a user, the ID of a snippet, the short code of a link, the site of an alias, the hash of a version's text, the destination of a link. Two things out of eight share a tone, so a letter, an icon or an ID always stands beside the colour.

One tone stands behind an icon or a letter (`Tile`). Two make a person (`Avatar`). Four make a piece of content, such as the text of a version or an old destination of a link (`Patches`), so that the same content is easy to find again. Two different contents look the same once in 1,680.

`tone-cases.json` holds fixed answers. An app that gives others would show the same user in other colours.

## Values to take along

A value that people use elsewhere (an ID, a hash, an address, a command) stands on a slip of paper: `Slip`. One click copies all of it.

- **It fits where text fits.** It is as high as its line and takes its size from it, so it works in a sentence or a row without rules of its own.
- **It shows what tells it apart.** A UUID or a hash shows eight characters. An address or a command shows whole, and is cut at the end where the room ends.
- **It only copies.** What opens something is a link, and what filters is a chip.
- **A person's slip has their circle** (`UserId`).

Use `CopyButton` for the one thing a page is about, `CopyIcon` in a row that shows a name in place of the value, and `CopyItem` in a menu. Plain `code` is for what people only read.

## Using it

Import through `#kit/`, for example `import { Menu } from "#kit/Menu.tsx"`. The `imports` field of `package.json` says where that is. Rules in an app's own CSS always win, because `kit.css` sits in a layer.

## Changing it

Change it in one app, look at the result in all three, and copy the folder. `diff -r` between two apps must print nothing except their test files.

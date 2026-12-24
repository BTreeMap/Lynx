# The kit

The look and the small controls that Lynx, Serval, Eider and Nuthatch share. The folder is the same in all four, file for file. A component that only one app needs belongs to that app.

It has four layers, and each works without the one above it.

1. `kit.css` is plain CSS. A page without React can use it, also under a content policy that forbids inline styles.
2. `tone.ts` turns any string into colours. `words.ts` shortens IDs and dates. `sizes.ts` says how long a text can be.
3. `answers.ts` keeps what the server said, with its rules in `times.ts` and `pages.ts`. It needs no React.
4. The `.tsx` files are thin React components over the classes in `kit.css`, and `useAnswer.ts` connects them to the answers. They need React and `lucide-react`, and know no router, no server and no app.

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

## What takes time

A page shows at once whatever is known, and nothing on it ever jumps. Two rules do this, one for the data and one for the layout.

**An answer is worth as much as its question is recent.** The server looked at some time after a question was sent, so the answer has every change made before that, and may lack those made since. When it arrived says nothing. `times.ts` turns this into a few comparisons, and `answers.ts` keeps one value for each `key` by them:

- A screen gets the value of the last visit in its first frame (`old`), and the new one when it is here (`fresh`). A form starts only from a `fresh` one, through `useStart`.
- After a change, call `changed(name)` to read again, `settle(source, value)` if the server answered with the new value, or `amend(name, how)` to make the same change to a value at hand.
- `ahead(source)` reads before a screen opens. Start with what the first page needs, next to the question who is here. `readAhead` does it for a link.
- Signing out calls `forgetAll()`. Values live in memory only, a hundred at most.

`times.test.ts` goes through every state that these rules can reach. They only compare times, so the order of the times is all that matters, and there are finitely many. It also breaks the rules one at a time and expects to find out. A new rule needs a broken version there.

**Nothing is drawn below a part of unknown height.** Put such a part in `Unroll`. While it waits, it is one line high and the parts below it are not drawn, but they are there and load. So every part gets its place once: what stands above it has its final height by then. One caret on the page moves, however many parts wait.

Before you reach for `Unroll`, see if the height can be known. A chart can draw its axes first. A long list can show its first rows and lead to the rest from the last one. Where one question follows another in the same place, as in tabs or a search, `useKept` leaves the old answer there until the new one is here.

## Using it

Import through `#kit/`, for example `import { Menu } from "#kit/Menu.tsx"`. The `imports` field of `package.json` says where that is. Rules in an app's own CSS always win, because `kit.css` sits in a layer.

## Changing it

Change it in one app, look at the result in all four, and copy the folder. `diff -r` between two apps must print nothing except their test files.

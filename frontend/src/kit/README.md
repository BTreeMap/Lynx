# The kit

The look and the small controls that Lynx, Serval, Eider and Nuthatch share. The folder is the same in all four, file for file. A component that only one app needs belongs to that app.

It has four layers, and each works without the one above it.

1. `kit.css` is plain CSS. A page without React can use it, also under a content policy that forbids inline styles.
2. `tone.ts` turns any string into colours. `words.ts` shortens IDs and dates. `sizes.ts` says how long a text can be.
3. `answers.ts` keeps what the server said, with its rules in `times.ts` and `pages.ts`. It needs no React.
4. The `.tsx` files are thin React components over the classes in `kit.css`. `useAnswer.ts` connects them to the answers, and `useAction.ts` runs what a button does. They need React and `lucide-react`, and know no router, no server and no app.

## Principles

- **Black and white belong to the icon.** Everything else is warm paper and ink. Colour marks a state.
- **Names have a voice.** A serif for what the user named, the system's own face for the rest. No font is downloaded.
- **One clear next step.** A screen has one `main` button. Others have a thin ring, and the rest go under `Menu`.
- **A picture before a word.** Prefer a tile, a chart or an icon to a sentence.
- **Close means related.** 8 px inside a thing, 16 px between things, 48 px between groups. `.line`, `.group` and `.page` hold these three distances, so a screen needs no margins of its own.
- **One column of words.** On a page, words start at its edge or at `--words` from it, whether a tile, a field's icon or a note's icon stands before them. Two columns a few pixels apart look like a mistake, even to people who cannot say where it is.
- **Weight rests in the middle.** `Gate` centres icon, name and button by weight. On a centred screen nothing stands beside words: an icon is heavier than it is wide, and pulls them to its side.
- **What is there stays put.** Nothing moves because something failed: see [What fails](#what-fails).
- **Say what a person does not know.** A prompt that was closed needs no message: whoever closed it knows, and the button is still there.
- **Someone is home.** The animal sleeps on locked and empty screens, and wakes when you reach for the button.

## The icon

An app has one drawing of its animal, `icon/mark.svg`, on a tile of 32 by 32. `src/kit/icons.sh` makes the files in `public/` from it, with the app's name from the title in `index.html`. `icons.test.ts` fails when the page does not offer one of them.

A phone cuts the tile to a shape of its own: an iPhone rounds the corners, and on Android the maker or the user chooses a circle, a rounded square or something else. `apple-touch-icon.png` and `icon-maskable-512.png` are therefore black to every edge. What makes the animal recognizable lies within a circle of 80% of the width, which no Android shape cuts.

## Colours from a string

`tone(id)` gives one of eight tones, and `tones(id, n)` gives up to eight that never repeat. The first tone stays the same however many you ask for. `data-tone` on an element sets `--hue` and `--step`, and the theme in `kit.css` sets how light and how strong the colour is.

Pass what identifies the thing: the full UUID of a user, the ID of a snippet, the short code of a link, the site of an alias, the hash of a version's text, the destination of a link. Two things out of eight share a tone, so a letter, an icon or an ID always stands beside the colour.

One tone stands behind an icon or a letter (`Tile`). Two make a person (`Avatar`). Four make a piece of content, such as the text of a version or an old destination of a link (`Patches`), so that the same content is easy to find again. Two different contents look the same once in 1,680.

`tone-cases.json` holds fixed answers. An app that gives others would show the same user in other colours.

## Values to take along

A value that people use elsewhere (an ID, a hash, an address, a command) stands on a slip of paper: `Slip`. One click copies all of it.

- **It fits where text fits.** It is as high as its line and takes its size from it, so it works in a sentence or a row without rules of its own. At the start of a `.line` its words stand on the edge, and its paper hangs over.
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

## What fails

The message stands where the person already looks, and nothing moves. Four places, by what can be done next:

| What failed | Where it says so | How long |
|---|---|---|
| Something typed, or sending it | Over the input, in a red ring | A moment, the ring until someone types |
| An action on a row, a page or a section | Over the second line, or over the section's title | A moment |
| Loading | `Unread`: the animal and **Try again**, which asks again for all that failed on the page | Until it is loaded |
| Signing in | Under the button of a `Gate`, and the animal shakes its head | Until the next try |

`InPlace` does the first two. The message lies over its children, which keep their room, their focus and what was typed.

- **It never blocks.** The first key, click, tap or paste brings the input back, and that key counts. A finger that only scrolls does not. So the timer is for someone who reads.
- **As long as reading takes.** `useBrief` gives 0.75 s to notice and then 17 characters a second, the speed subtitles allow adults, and never less than 2 s.
- **One line on a phone.** That is 24 characters in the narrowest row. The place shows what failed and the button shows what to do next, so the message gives only the cause: "Already taken", "No response", "Could not save". Never a status code or the name of an exception: they help only who can open the developer tools, and are there. It is a phrase without a full stop, and sentences from a server lose theirs (`alone`). A longer one, which is rare, gets a second line.
- **An input stays solid under it.** Only its text turns transparent. iOS hides the caret of an input that is itself see-through.

`useAction` holds the message of one action, so each row has its own. Throw `Invalid` to name the field whose value was turned down, and call `clear` when someone types. What does not exist is an answer and no failure: its source gives `null`, and the page shows `Empty`.

Advice is no error. It is amber, has an icon, and stays.

## Using it

Import through `#kit/`, for example `import { Menu } from "#kit/Menu.tsx"`. The `imports` field of `package.json` says where that is. Rules in an app's own CSS always win, because `kit.css` sits in a layer.

## Changing it

Change it in one app, look at the result in all four, and copy the folder. `diff -r` between two apps must print nothing, except that the tests in Lynx import vitest.

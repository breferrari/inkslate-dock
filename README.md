# inkslate dock (prototype)

> **This is a spike.** It was an experiment to learn what a `dessen` app can do for
> [inkslate](https://github.com/breferrari/inkslate). It is not maintained and gets no new features.
> The reader app will be built in the inkslate repository, from its Phase 2 plan.

A [dessen](https://github.com/Free-Ink/dessen) app that shows the frame an
[inkslate](https://github.com/breferrari/inkslate) host renders for a reader.
It is a prototype for inkslate's live dock, kept here while that work is
planned.

The host renders a 2-bit BMP at the reader's size. The app fetches it to the
card with the reader's pull token and draws it from there, a strip of rows at
a time, so the frame never sits in the app's memory. The last frame is kept on
the card and drawn at once on the next launch.

| | |
|---|---|
| `src/main.rs` | Settings, the fetch, the kept frame, the keys. |
| `src/frame.rs` | A 2-bit BMP on the card drawn as three 1-bit planes. |
| `tests/` | Screen tests for `dsn test`, with frames the host rendered. |

## Settings

A file named `dock` in the app's folder on the card
(`/plugins/inkslate-dock/dock`): the frame's address on the first line and
the reader's pull token on the second.

## Keys

A tap or Confirm fetches again. Previous and Next set the frontlight. Back
leaves.

## Working on it

With [`dsn`](https://github.com/Free-Ink/dessen-cli) installed:

```sh
dsn test      # the screen tests, on the dessen runtime built into dsn
dsn build     # build/plugin/inkslate-dock/: copy it into /plugins/ on the card
```

## Known gaps

- The three inks all draw black on an X4 Pro; the grays are not shown yet.
- The firmware's drawing area is smaller than the panel, so a frame the size
  of the panel loses its right and bottom edges.
- A frame is fetched only on a tap or a key: dessen has no timed wait yet.

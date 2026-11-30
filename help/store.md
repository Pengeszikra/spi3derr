# The store (7)

The store is a **library of models that outlives the program**. In spider-paint it was a second 3D view in the page:
what was in it was gone when the page closed, unless the scene was saved. Here every model is a file.

**7** opens it as a pane on the left: the models, a line to find them, the chosen one turning in a little 3D view, and
its size, tags and how often it was used.

| Key (the store has the keys) | Action |
|---|---|
| ↑ ↓ PgUp PgDn Home End, the wheel | Choose a model |
| letters | Find: every word must be in the name or the tags (`#tag` works too) |
| Enter, a double click | Use it: it becomes the **brush**; back in the picture, **M** puts a copy down at the cross, every time |
| Delete, Delete | Take it out of the store (two presses) |
| Tab, a click on the picture | The keys go back to the picture (the pane stays open; 7 brings the keys back) |
| Esc | Clear the find line; then close |
| 7 | Close |

Outside the pane: **K** keeps the selection (or the object under the cross) in the store, named after it; the line
under the picture says whether it was new.

## Commands

| Command | Action |
|---|---|
| `/store` | Open it |
| `/store add name #tag #tag` | Keep the selection under that name, with tags (`/keep` is the same) |
| `/store find words` | Open it with the find line filled in |
| `/store use` | The chosen model becomes the brush |
| `/store rename new name` | Rename the chosen model |
| `/store tag +wood -old` | Add and take off tags |
| `/store rm` | Take the chosen model out |
| `/store prism` | The brush is a prism again |
| `/store where` | The store's folder |

## What makes it work better

- **Kept once.** A model's id is the hash of its points and faces, with its foot moved to the origin first: the same
  chair kept twice, from two places of the scene, is one entry ("already in the store as …"). A different model under
  a name in use gets `name 2`.
- **Safe on disk.** Every file is written whole under a temporary name, then renamed over the old one: a crash or a
  full disk leaves the old file, never half of one.
- **The index heals.** `index.json` (names, tags, sizes, uses) is only a cache: a model file it does not list (an
  older index, a file copied in from another machine) is taken back in, an entry whose file is gone is dropped.
- **Plain files.** A model is a 3Draft scene file (`<id>.3draft`), so spider-paint opens it too, and `/l` loads it.
- **Ready to put down.** Models are kept with their foot at the origin, so M stands them on the face under the cross,
  turned to its normal.
- **The model library**: the scenes of [3draft-models](https://github.com/Pengeszikra/3draft-models) come after your own
  models, marked `lib` (find them all with `library`). Enter fetches the chosen one (with `curl`, once; then it is kept in
  `~/.cache/spi3derr/3draft-models`) and makes it the brush for M, its foot at the origin. They cannot be removed or renamed.
- **Built-in stock**: spider-paint's timber (lath, board, plank, beam, plywood) and a few solids (cube, brick, slab),
  always there, never written.

The folder is `$SPI3DERR_STORE`, else `$XDG_DATA_HOME/spi3derr/store`, else `~/.local/share/spi3derr/store`;
`--store DIR` picks another, `--no-store` keeps nothing.

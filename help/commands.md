# Commands (Enter, then /)

**Enter** opens the box on the bottom line. A plain word targets the object (or star) whose name holds it; a text
starting with **/** is a command. ↑ ↓ in an empty box bring back earlier lines (kept in `~/.spi3derr_history`).

| Command | Action |
|---|---|
| `/l name`, `/load name` | Load a scene: a built-in one, one of the model library [3draft-models](https://github.com/Pengeszikra/3draft-models) (part of the name is enough), or a `.3draft` / `.scene.json` file. `/l` alone opens the **scene list**: type to find, ↑ ↓ PgUp PgDn, Enter opens, Esc closes. The library is fetched with `curl` and kept (`~/.cache/spi3derr/3draft-models`), so a scene seen once opens offline; `SPI3DERR_LIBRARY=dir` uses a local checkout |
| `/merge name` | Add a scene's objects to this one (`/merge` alone: the scene list) |
| `/new [name]` | An empty scene |
| `/w [file]`, `/save` | Save the scene as a 3Draft scene file (the file it came from, else `name.3draft`) |
| `/ls` | The objects' names |
| `/fit`, `/reset` | The whole scene in view |
| `/view front` | back, left, right, top, bottom, iso: look at the target (or the scene) from there |
| `/rot deg [x\|y\|z] [foot\|centre\|own]` | Turn the selection (see [Turning things](rotate.md)) |
| `/mat name [#rrggbb]` | Choose a material, recolour it, or make a new one |
| `/fov deg`, `/zoom n` | The field of view |
| `/outline [on\|off]` | The edge lines (off at the start, as in spider-paint) |
| `/store …`, `/keep name #tag` | The [store](store.md) |
| `/md file` | Show a markdown (or code) file in the help panel |
| `/help [word]` | This help; with a word: where it is first said |
| `/q` | Quit (Ctrl+C too) |

## Built-in scenes

globe · stars (built in) · and every scene of [3draft-models](https://github.com/Pengeszikra/3draft-models): bridge · human · betterman · lark-4 · UP-Explorer-deployed · … (`/l` lists them)

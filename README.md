# spi3derr

**spi3der in Rust.** The newest member of the [spi3der](https://github.com/Pengeszikra/spi3der) /
[Spider Paint](https://github.com/Pengeszikra/spider-paint) family: a 3D workshop for [3Draft](https://github.com/Pengeszikra/3Draft)
scenes, **in the terminal and as a desktop application** (`spi3derr --desk`), with **no dependencies** (only Rust's standard
library). It is the Rust counterpart of Spider Paint's Deno version, and won the **Black Hole Benchmark** as `spid3err--opus`.

```sh
cargo install spi3derr
spi3derr                       # the globe
spi3derr --desk                # in a desktop window, drawn on the GPU
spi3derr UP-Explorer-deployed  # any scene of the model library, or a .3draft file
spi3derr --pack models/ --to packed/   # v1 / v2 .3draft files rewritten in the compact v3 form (in place without --to)
```

**?** is the help, **Enter** finds an object or runs a `/command`, **Ctrl+C** quits.

![spi3derr --desk: LARK-4 in the desktop window, with the HUD](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-lark.png)

The same program in the terminal:

![The globe: the cursor lies on the sea](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/globe.png)

## What it does

**Fly and target.** W A S D R F are speed steps (the arrows are W A S D), a drag turns, **T** / **Tab** pick a target and orbit it.
The cursor lies **on the surface** under the pointer, see-through ones too (the sea); **O** lets the pointer through an
object.

![UP Explorer from the model library](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/up.png)

**Every model, one list.** `/l` opens the built-in scenes and the shared library
[3draft-models](https://github.com/Pengeszikra/3draft-models): type to find, Enter opens. Files come through `curl` and are
kept for offline use.

![The scene list](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/list.png)

**Stories.** `/l story` opens Spider Paint's recorded builds and animated films (LARK–4C / Last Light): **`/play`**, **`/play 1` … `/play 8`** for the speed, `/seek`, **← →** chapters, the story's camera and its captions; `/leave` keeps what stands.

**Light and glow.** Materials with metal, roughness, alpha and emit. Emitting faces light what is near them (**C**), and
with the light off (**L**) only what glows shows.

![Wyoming, the light off: only the lamps](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/glow.png)

**Shaders without pictures.** `/proc rust`, `marble`, `wood`, `granite`, `patina`, `worn`: patterns computed from the point in
space; `cloud` and `foliage` fill a closed mesh with voxels. `/proc demo` shows them all.

![Procedural materials: rust, marble, wood, granite, patina, worn paint, a cloud and trees](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-proc.png)

**Show it.** `/spot name` keeps places of the camera with the scene, **`/demo`** shows the scene at them and changes nothing,
`/demo tour` flies through them, `/demo-save` and `/tour-save` make a file that opens that way (in Spider Paint too).

**Measure, exactly.** **K** the ruler, a double click on a gizmo's arrow the exact distance (`5cm`, `++ 2m x 3` for copies).

**Build.** **M** puts a model down on the face under the cursor, **G** **R** **S** move, turn and size (axes, typed
values), **Q** edits points, lines and faces (extrude, fill, flip), **P** the material panel, **U** undo. The store (**7**)
keeps models as plain 3Draft files, and shows the library too.

![The store: a library model as the brush](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/store.png)

**An AI builds with you (MCP).** `spi3derr --mcp` is an MCP server for GitHub Copilot, Claude, Codex…: it steers the
spi3derr open in your terminal, live (or a scene of its own when none is open). VS Code `.vscode/mcp.json`:
`{"servers": {"spi3derr": {"type": "stdio", "command": "spi3derr", "args": ["--mcp"]}}}`; Claude Code:
`claude mcp add spi3derr -- spi3derr --mcp`. Tools: `state`, `command` (any slash command), `add_box`, `add_mesh`, `group`, `ungroup`, `instance`,
`transform`, `recolor`, `remove`, `camera`, `air`, `render` (a PNG), `save`, `search_assets`, `import_asset`. See `?` → MCP.
**Modeling skills** built in, so the AI models better: the `modeling_skill` tool, the `skill://` resources and the prompts
(13 skills: low-poly, hard-surface, architecture, organic, characters, …, geometry validation), [MODELING-SKILLS.md](MODELING-SKILLS.md).

**Free models.** `/import chair`, `/import spaceship --max 500`, `/import tree --source kaykit`: the low-poly CC0 models of
OmniMod (Kenney + KayKit), 3DAssets.dev and Grab3D in the list, Enter puts one down at the cross (M puts down more);
`/import https://…/model.glb` takes a model file (OBJ + MTL, glTF, GLB, STL, PLY), `/import pdb:1BNA` a molecule from the
Protein Data Bank. Geometry and colours only (a texture's colours become face colours); each object keeps its source and
licence. MCP: `search_assets`, `import_asset`.

**VV, the vector sketch.** V V (or `/vv`): loose strokes on an object or on a virtual sphere, a click inside a closed shape fills it with quads only (Spider Paint's VV in Rust: `src/vv.rs`, the same counts as its tests; what is closed to the eye fills at every size, with straight lines too), Enter keeps it.

**A real place as a model.** `/area Pomáz 2km` (or a latitude and longitude, or a box; `res 1` … `6` for a coarser or finer terrain, 2 the default; where nothing is mapped, the terrain alone): the terrain from the Copernicus
DEM, the roads and the buildings from OpenStreetMap, without AI, the same every time. The metadata names the sources.

**Drive, walk, fog, sky.** `/drive-car` (arrows, Space, Esc; with the HUD a steering wheel), `/walk` or `. .` (stand on
the surface and walk on it, W S A D, Esc), `/fog 2k`, `/bg dusk`.

**Real groups.** Ctrl+G (`/group name`) makes one object of what is selected: a click, Tab, G R S, the gizmo, Ctrl+D,
Shift+X, the store and the AI all take the whole group; groups nest, **Q** goes into one, Esc comes back out. One thin
purple box marks all that is selected.

**Walls, rods, smooth surfaces, words.** A material can make more of a simple mesh: **`/thick 2cm`** walls of its faces,
rods of its lines and balls of its points, **`/frame`** beams along the edges, **`/organic`** one melted body,
**`/curve`** a smooth surface; `/mat none` (∅) leaves a face out, a window in a wall. Q goes on editing the simple mesh, `/bake`
makes plain faces of what is seen. **N N** (`/text words`) puts down solid letters. The files are Spider Paint's, which has the
same.

**Two gizmos.** (G: the gizmo; G G: the free move.) `\` (ű) switches between the gizmo standing on the surface and a **free** one: six arrows along the
model's own axes (or the world's), **g** move, **'** (á) turn + size, x y z keep an axis, [+] a copy.

**From Spider-Diorama.** The **gizmo** (G): the ring turns a model round its up, the arrows move it along the
surface (the foot following it), the dot slides it, ▲ ▼ size it, the top arrows lean it; Alt + drag and Ctrl+D copy it.
The **blade** (Y Y): a katana on the surface under the cross, `.` cuts the model along its plane (closed halves, the
smaller one goes). **Bevel** (Ctrl+B in the edit mode, with Spider Paint's fixes for concave corners, flat lines and mixed
points), **Ctrl+D** in the edit mode doubles the selection, **.** in VV fills under the pointer, `/lock` and `/unlock`.

**Also:** markdown in colour (`spi3derr --md README.md`), one frame to stdout (`--once --cols 120 --rows 40`), star maps
(`spi3derr stars`).

## Fast

About 60 frames a second in the terminal: points are projected once per object, nothing is allocated per face, and the
picture is drawn twice as fine when still, once a pixel while moving. The globe takes ~2.7 ms a frame at 120 × 40.

```sh
cargo test --release                                          # 155 tests
cargo test --release frame_bench -- --ignored --nocapture     # the frame time
```

## As a desktop application

spi3derr is a desktop application too: `spi3derr --desk` opens the same workshop in its own window instead of the terminal,
the picture drawn on the GPU (OpenGL), sharp at the screen's full resolution: the same keys, commands, help,
store, stories and MCP, with Spider Paint's HUD on at the start: two sticks, one line of keys, the materials (a press, then
a click paints), the pipette, and the material panel (**P**).

![The HUD and the material panel](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-panel.png)

```sh
spi3derr --desk                               # the globe
spi3derr --desk bridge --size 1600x1000       # a scene of the model library
spi3derr --desk my.3draft --do "/fog 2k; /bg dusk"
spi3derr --desk bridge --shot frame.png       # draw, save a PNG, quit
```

![The service bay: a forklift, its crew and the droid](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-service-bay.png)

![Wyoming, on the night background](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-wyoming.png)

![A real place: the terrain, roads and buildings of Pomáz and Csobánka](https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/desk-pomaz.png)

It takes over from [spi3desker](https://github.com/Pengeszikra/spi3desker), which was a program of its own and is now obsolete.

macOS (Cocoa) and Linux (Xlib + GLX), still without dependencies: the system's own libraries are opened only when the window
is asked for. `SPI3DERR_FONT=20` sets the text's cell height in points. `cargo install spi3derr --no-default-features` builds
the terminal program alone. The glyphs are DejaVu Sans Mono (Bitstream Vera / DejaVu licence) and emoji silhouettes from Noto
Color Emoji (OFL).

## Tüskék és Gyökerek

spi3derr is made in [Tüskék és Gyökerek](https://tuskek-es-gyokerek.vercel.app/?lang=en), an independent software
workshop: 3Draft, HEXAW, Spider Paint, Five Percent and spi3der. Fewer dependencies, more room to create.

<p align="center">
  <a href="https://tuskek-gyokerek.petervivo.chatgpt.site/">
    <img src="https://raw.githubusercontent.com/Pengeszikra/spi3derr/main/assets/tgy-logo.webp" alt="Tüskék és Gyökerek" width="220">
  </a>
</p>

## License

[MIT](LICENSE) © 2026 Vívó Péter

## Content responsibility

**We provide the tools. You create the worlds. You are responsible for what you create.**
(*Mi biztosítjuk az eszközöket. Te teremted a világokat. Te felelsz azért, amit létrehozol.*)

This is a general-purpose 3D creation tool for people and AI agents; the content made with it is its makers' responsibility, not endorsed by the developers. Full text: [DISCLAIMER.md](DISCLAIMER.md) · [magyarul: DISCLAIMER.hu.md](DISCLAIMER.hu.md). It does not change the [LICENSE](LICENSE).

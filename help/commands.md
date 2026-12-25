# Commands (Enter, then /)

**Enter** opens the box on the bottom line. A plain word targets the object (or star) whose name holds it; a text
starting with **/** is a command; a **-** first counts as **/** too (on a Hungarian keyboard / needs Shift+6). The bottom
line shows only while it is in use (the box, a message, help); the status line stays on top. ↑ ↓ in an empty box bring back earlier lines (kept in `~/.spi3derr_history`).

### `/l name`, `/load name`

Load a scene: a built-in one, one of the model library [3draft-models](https://github.com/Pengeszikra/3draft-models) (part of the name is enough), or a `.3draft` / `.scene.json` file. `/l` alone opens the **scene list**: type to find, ↑ ↓ PgUp PgDn, Enter opens, Esc closes. The library is fetched with `curl` and kept (`~/.cache/spi3derr/3draft-models`), so a scene seen once opens offline; `SPI3DERR_LIBRARY=dir` uses a local checkout

### `/merge name`

Add a scene's objects to this one (`/merge` alone: the scene list)

### `/play`, `/play 0.5` … `/play 8`

A **story** (`/l story`, the stories of the model library, or a Spider Build file): play / pause, or play at that speed. Animated stories play their film: the objects move, the lamps pulse, the recorded camera drives the view and the captions run under the picture

### `/seek seconds`, `/chapter [n]`

The story: go to a moment; go to chapter n (`/chapter` alone lists them). **Home** / **End** the beginning / the end (the arrows fly, as W A S D)

### `/cam`

The story's camera on / off (moving the camera yourself lets it go)

### `/leave`

Leave the story: what stands at that moment stays, as ordinary objects to edit

### `/new [name]`

An empty scene

### `/w [file]`, `/save`

Save the scene as a 3Draft scene file (the file it came from, else `name.3draft`; a name without an ending gets `.3draft`). It is written as version 3, spider-paint's compact form: every material once per mesh (`mats`, `faceMats` in runs), faces as point-index lists, the points rounded to about a millionth of the mesh's size, only the colours that are not their material's (a file about a third of the old size). Version 1, 2 and 3 files all load

### `/ls`

The objects' names

### `/fit`, `/reset`

The whole scene in view

### `/view front`

Back, left, right, top, bottom, iso: look at the target (or the scene) from there

### `/rot deg [x\|y\|z] [foot\|centre\|own]`

Turn the selection (see [Turning things](rotate.md))

### `/mat name [#rrggbb]`

Choose a material, recolour it, or make a new one. `/mat none`: **∅**, what is painted with it is not there

### `/thick 2cm`, `/frame`, `/organic 0.6`, `/curve 1`, `/curve res 16`

What the chosen material **makes** of the faces, lines and points it is on: walls, rods and balls; a frame of beams; one
melted body; a smooth surface. `off` ends each. See [Building](building.md)

### `/bake`, `/bake all`

What the materials make of the object under the cross (the selection; in Q the edited one; every object), as plain faces

### `/text words`

Solid letters where you look (**N N**); `\n` starts a new line; in Q on a text: other words

### `/rename name`

The object under the cross (or the target), or its group, gets another name; a taken one gets a number

### `/fov deg`, `/zoom n`

The field of view

### `/area 47.6475 19.002 3km`, `/area Pomáz 2km res 4`, `/area S W N E`

**A real place as a model**, without AI (`res 1` … `res 6`: the terrain grid, 50, 25, 12, 8, 5, 3 m; the higher, the finer; 2 is the default. The heights are Copernicus' ~30 m, so a finer grid follows them closer and drapes the roads better but adds no new hills; at res 5–6 a large area is heavy. Where nothing is mapped, or OpenStreetMap does not answer, the terrain alone comes): the terrain (Copernicus DEM GLO-30, ~30 m, smoothed), the roads (draped on it, as wide as their kind) and the buildings (standing on it, as tall as mapped: height, levels × 3 m, or by their kind) from OpenStreetMap, in 500 m tiles, 1 unit = 1 m. A place's name is looked up (Nominatim); without a size its own box (at most 8 km a side). It needs curl and the network; the scene's metadata names the sources (© OpenStreetMap contributors, ODbL; Copernicus WorldDEM-30), keep them when you share it. `/w name.3draft` saves it, `/drive-car` drives it

### `/import`, `/import --source kenney`

**Browse the free models**: the sources first (OmniMod, Kenney, KayKit, 3DAssets.dev, Grab3D, Poly Haven), **Enter** lists the chosen one's categories (with how many models each holds), **Enter** again its models, the lightest first (type to narrow), **Enter** puts the model down at the cross. **Esc** steps back: the models → the categories → the sources → closed. `--source` opens a source's categories straight away

### `/import chair`, `/import spaceship --max 500`, `/import tree --source kaykit`

**Free models**: the matches of the libraries in a list (OmniMod: Kenney + KayKit, about 6000 low-poly CC0 OBJ models; 3DAssets.dev and Grab3D, CC0 GLB; `--source polyhaven` for Poly Haven), the low-poly ones first, with their triangles, licence and size; type to narrow, **Enter** puts the chosen one down at the cross (standing on the face under it), selected (**G** moves it) and as the brush (**M** puts down another). `--max 500`: at most 500 triangles; `--source omnimod · kenney · kaykit · 3dassets · grab3d · polyhaven`: one library. Geometry and colours only: polygons stay polygons, the parts make a group, materials keep colour, see-through, metal and glow, a textured face takes its texture's colour (PNG). Every object keeps its source, address, author and licence (`asset` in the file). Through curl, kept in the cache (`~/.cache/spi3derr/assets`)

### `/import https://…/model.obj`

A model file by its address: OBJ (+ the MTL and textures beside it), glTF, GLB, STL, PLY (the licence is unknown: check the source)

### `/import pdb:1BNA`

A molecule from the Protein Data Bank: the real atom coordinates as spheres (CPK colours, one object an element) and the bonds in two objects: stated by the file, and worked out from distance (two materials); 1 unit = 1 nm

### `/vehicle starship · car · none`, `/drive-starship`

How the camera moves: the **starship** (a star map starts as one: speed levels scaled by the nearest surface, T turns to a target and brakes there, see [Flying](flying.md)), the car, or the plain camera

### `/drive-car`, `/drive`

**Drive a car** on the scene's ground (1 unit = 1 m), as in spider-paint: **↑** / W gas, **↓** / S brake and, once stopped, reverse, **← →** / A D steer, **Space** handbrake, **Esc** (or `/drive` again) gets out. With the HUD a see-through steering wheel stands above the round keys, turned as the front wheels are. The car keeps to the highest not-steep surface under it (it climbs slopes and kerbs, not walls); the faster, the less the wheels turn. The terminal never says when a key is let go, so a press holds for half a second and each repeat a little more; a key already held (↑) stays held while another (←) repeats

### `/stand`, `/stand off`

The stand (; ;): the eye stays here, only looking round and zooming

### `/walk` (or `. .`)

**Walk**: down on the surface below the eye, at a person's eye height (1.62 m), looking ahead level (on a small planet down by
the horizon's dip); the flight stops, the target lets go. Then it **walks**: W S forward and back, A D sideways (the
arrows too), a level a press as the flight (one: 1.4 m/s, two: a run of 4.2 m/s); the feet stay on the ground, up and
over steps up to 0.6 m, falling off higher edges; round a planet the view is carried with the feet. Space stops, Esc ends
it (the eye stays). `. .` is two quick dots (the first one's turn of the object under the cross is taken back)

### `/group [name]`, `/ungroup`, `/enter`, `/leave`, `/groups`

What is selected (B) becomes one **group** (Ctrl+G), handled as one object from then on; `/ungroup` takes the group
under the cross apart by one level; `/enter` (Q on a group) goes into it, `/leave` (Esc) comes back out; `/groups` lists
the tree. See [Building](building.md)

### `/gg [free | stand | local | global | move | size | x | y | z | copy | off | name]`

The gizmo (G) by command: which one (the free one or the one standing on the surface, `\`), and with the free one on
its axes, tool, kept axis and a copy beside it; `/gg name` puts it on that object or group

### `/lock`, `/unlock`

The target (or the model under the cross, its whole group) is **locked**: it cannot be deleted, moved (G, the gizmo), edited (Q) or cut
(the blade); `/unlock` frees it. Saved with the scene (`"locked": true`, as Spider Paint's planet bases)

### `/fog 800`, `/fog 2k`, `/fog off`

**Fog**: the world fades into the background colour by that distance (metres; `k` = ×1000). Saved in the scene's `view.fog`

### `/bgcolor #rrggbb`, `/bg #abc`

**The background colour** behind the scene: a colour, or `sky` `dusk` `night` `paper`, or `theme` (the terminal's dark ground). Black while the light is off (L). Saved in the scene's `view.background`

### `/mcp`

Whether this spi3derr listens for an AI (127.0.0.1:7373): see [MCP](mcp.md)

### `/edges [on\|off]`, `/outline`

The edge lines (off at the start, as in spider-paint)

### `/hud [on\|off]`

The [HUD](hud.md): sticks, a line of keys, materials. The window starts with it, the terminal without

### `/palette [on\|off]`, `/zen [on\|off]`

The material panel (P); only the picture (Z)

### `/proc rust [seed n] [scale x] [amount 0..1] [edge w]`, `/proc off`, `/proc demo`

The current material's [shader](building.md): rust, marble, wood, granite, patina, worn, cloud, foliage; alone it says the one it has. `demo`: a sample of each beside the scene

### `/spot name`, `/spot-go name`, `/spot-delete name`, `/spots`, `/spot-time`

Camera places kept with the scene: see [Demo](demo.md)

### `/demo`, `/demo tour`, `/demo story`, `/demo off`, `/demo-save name`, `/tour-save name`

Show the scene at its spots, only moving round: see [Demo](demo.md)

### `/ruler`, `/freeze`, `/light`, `/glow`

The ruler (K), the freeze (;), the light (L) and the glow (C); `on` or `off` sets them

### `/by 2m`, `/by ++ 2m x 3`

With the gizmo on: the exact distance along the arrow double-clicked last (a ring: degrees, a sizing bar: a factor); `++` copies

### `/add prism · box · cylinder · cone · pyramid · sphere [size]`

A shape of the current material at the cross, with the gizmo on it; M puts down more

### `/go name`, `/go x y z`

Target an object, or put the camera at a point

### `/png [width] [name]`

The picture of the view into a PNG file (the terminal's renderer; 1600 wide by default)

### `/clear`, `/ver`

Forget the VV sketch; the version

### `/vv`, `/vv off`, `/vv clear`, `/vv tol <x>`, `/vv cell <x>`, `/vv radius <r>`, `/vv sphere`, `/vv extrude <d> [normal\|radial\|directional]`

**VV, the vector sketch** (also V V: V twice quickly), as Spider Paint's: a left drag draws a stroke on an object (it follows its surface) or beside it on a virtual sphere round the target (made only by a stroke that starts beside the objects); strokes need not meet (ends nearer than the tolerance, 1.6 cells where you draw, join; overshoots are trimmed). A click (or `.`, with the pointer there) inside a closed shape fills it with quads only: a green preview, Enter keeps it as an object (vv-1, …) in the current material, with a height handle on it: drag its knob up the fill's normal to push it out into a solid (and back down to flat; one undo step a drag), Esc drops it (a second Esc leaves VV), Backspace takes the last stroke back. The right button still turns the view. The sketch is saved with the scene (`vvSketch`), also a sketch alone

### `/sketch on`, `/sketch off`

Show or hide the VV sketch (hidden, it stays and is saved)

### `/store …`, `/keep name #tag`

The [store](store.md)

### `/md file`

Show a markdown (or code) file in the help panel

### `/legal`, `/legal en`, `/legal hu`

The content disclaimer in the help panel (without a language: the system's, LANG)

### `/help [word]`

This help; with a word: where it is first said

### `/q`

Quit (Ctrl+C too)

## Built-in scenes

globe · stars (built in) · and every scene of [3draft-models](https://github.com/Pengeszikra/3draft-models): bridge · human · betterman · lark-4 · UP-Explorer-deployed · … (`/l` lists them)

**From the command line:** `spi3derr --pack FILE.3draft | DIR … [--to DIR]` rewrites v1 / v2 scene files in the compact v3 form without opening them: in place, or into DIR with `--to`; a folder means every `.3draft` and `.scene.json` in it. Only the meshes change (prototypes stay prototypes, nothing it does not know is dropped); a story, a game or a v3 file is left alone. Each line says the size before and after (the model library: 101 MB -> 49 MB).

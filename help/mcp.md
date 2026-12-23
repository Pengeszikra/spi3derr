# MCP: an AI builds in spi3derr

**spi3derr** carries an MCP server, so an AI (GitHub Copilot, Claude, Codex, Gemini CLI, anything that speaks MCP) can build,
look and steer the scene. There is nothing to install beside spi3derr.

- `spi3derr --mcp` is the server: it speaks MCP on stdio. Put this command into the AI's MCP settings.
- The spi3derr open in your terminal listens on **127.0.0.1:7373** (only this computer). The server passes every tool call
  to it, so what the AI does shows up **live** in front of you. `/mcp` tells whether it listens.
- When no spi3derr is open, the server works **alone**, on a scene of its own in memory: the AI can still build, render (a
  PNG picture) and `save`; then `/l file.3draft` opens the result. `spi3derr --mcp bridge` starts it from a scene.

The terminal program itself cannot be the server: its stdin and stdout are your keyboard and the picture.

## Set up

**VS Code + GitHub Copilot** (agent mode): `.vscode/mcp.json` in the project (or *MCP: Add Server…* in the command palette):

```json
{
  "servers": {
    "spi3derr": { "type": "stdio", "command": "spi3derr", "args": ["--mcp"] }
  }
}
```

Then Copilot Chat → **Agent**, the tools icon shows spi3derr's tools.

**Copilot CLI:** from the shell (it goes into `~/.copilot/mcp-config.json`):

```sh
copilot mcp add spi3derr -- spi3derr --mcp
copilot mcp get spi3derr        # its state and tools
```

or `/mcp add` inside copilot.

**Claude Code / Codex:**

```sh
claude mcp add spi3derr -- spi3derr --mcp
codex mcp add spi3derr -- spi3derr --mcp
```

**Claude Desktop** (`claude_desktop_config.json`):

```json
{ "mcpServers": { "spi3derr": { "command": "spi3derr", "args": ["--mcp"] } } }
```

If the AI cannot find `spi3derr`, give the full path: `~/.cargo/bin/spi3derr` (`which spi3derr` prints it).

## The tools

### `state`

The scene: objects (name, faces, centre, size), bounds, camera, light, fog, background, materials, the car

### `command`

Any slash command as you would type it: `/l bridge`, `/fit`, `/view top`, `/drive-car`, `/fog 2k`, `/bg dusk`, `/w file`

### `add_box`

A box in metres, standing on `foot` (default the origin) or around `center`; `color` or a palette `mat`

### `add_mesh`

An object from `positions` and `faces` (convex, counter-clockwise seen from outside; `{v, mat, color}` for a face's own material, "∅": not there), with
`edges` (`{v: [i, j], mat, crease}`: rods) and `points` (`{v: i, mat}`: balls) of a thick material

### `material`

Make or change a material: `color`, `metal`, `rough`, `alpha`, `emit`, `soft`, and what it makes of the mesh: `thick`
(metres or "2cm"), `frame`, `organic` + `blend`, `curve` + `curve_res` (see [Building](building.md))

### `add_text`

`text` as solid letters: `at` (the middle), `height`, `rotate_y`, `lying`, `mat` or `color`

### `rename`, `bake`

Another name for an object or a group (`name`, `to`); what the materials make of it as plain faces

### `group`, `ungroup`

`group`: `name` and `members` (objects or groups: they nest) become one group; its name then works wherever an object's
does, and you handle it as one model. `ungroup` takes it apart by one level. `state` shows each object's `group` as a
path (`room/table`)

### `instance`

Copies of an object or of a whole group (`source`): `copies: [{ at, scale, rotate_y, color }]`, each with its foot at
`at`. A repeated thing is modeled once and placed with this

### `transform`

`scale` (from the foot), `rotate_y` (degrees), `move`, `foot_to`; an object or a whole group, by name

### `recolor`, `remove`

Colour or material; take it out (**U** undoes it, as anything the AI did); an object or a whole group

### `camera`

`fit`, `eye`, `yaw` / `pitch`, `fov`, `look_at` a point or an object

### `air`

`background`, `fog`, `light`, `glow`

### `render`

What the camera sees, as a PNG the AI can look at

### `save`

A `.3draft` file in spi3derr's folder

### `search_assets`

Free models: `query`, `maxTriangles`, `source` (omnimod, kenney, kaykit, 3dassets, grab3d, polyhaven), `limit`; low-poly first, an unknown triangle count is null

### `import_asset`

Put one down, its foot at `at`: `source` + `id` (from search_assets), or `query` (+ `max_triangles`), `url`, `pdb`; `name`, `rotate_y`, `scale` or `height`, `copies: [{at, rotate_y}]`. Every object keeps its source and licence

1 unit = 1 metre, y is up, the ground is y = 0.

## The port

`SPI3DERR_MCP_PORT=7374` gives another port (to both: the open spi3derr and the server's settings, as `env`). A second
spi3derr finds the port taken and does not listen: `/mcp` says so.

## Modeling skills

Thirteen modeling skills are built in (low-poly, hard-surface, architectural, organic, character, reference, scene composition, scientific, procedural, face materials, mesh topology, scale and proportions, geometry validation), so an AI models better than with the bare tools. It gets them three ways: the read-only `modeling_skill` tool (no name: the list; a name: the skill), the resources `skill://<name>`, and the prompts `<name>` (argument `brief`; VS Code Copilot shows them as `/mcp.spi3derr.<name>`). The server's instructions ask it to read the fitting one before modeling and to end with `geometry-validation`. The files: `skills/<name>/SKILL.md`.


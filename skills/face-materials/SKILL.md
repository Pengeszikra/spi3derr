---
name: face-materials
description: Design texture-free surface appearance through materials assigned to mesh faces.
---
# Face Materials

## Workflow
1. Define the material palette according to physical or visual roles. Use the actual documented material fields; do not invent PBR channels.
2. Select faces or coherent regions and assign material references. Reuse shared material definitions rather than creating nearly identical copies.
3. Replace UV palettes and decals with face assignments, localized geometric partitions or supported procedural materials. Do not add unnecessary geometry to imitate every pixel.
4. Replace texture-based wear, wood grain or stone variation with supported shader parameters or intentionally generated geometry where justified. Distinguish surface color from true relief.
5. Treat live shaders as optional and profile on target hardware. For static expensive effects consider a regenerable mesh bake when supported; preserve source parameters.
6. Inspect material boundaries, transparency sorting, readability and lighting in multiple views. Verify that the scene requires no image textures or UV unwrap workflow.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

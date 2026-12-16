---
name: procedural-modeling
description: Generate repeatable editable structures, instances and procedural face materials.
---
# Procedural Modeling

## Workflow
1. Define inputs, units, seed, bounds and expected output before generation. Choose stable names and local frames.
2. Use parametric sections, repetition, symmetry and modular instancing. Separate source geometry from generated representation where possible.
3. Generate surface variations as face regions or supported material parameters. If a feature affects silhouette, use geometry rather than a painted approximation.
4. For voxel-derived materials, omit empty cells and hidden internal faces where valid; merge adjacent coplanar faces only when their material and topology permit it.
5. For expensive live effects, consider deterministic baked mesh output or simpler distant representations; measure geometry, memory and fragment costs rather than assuming improvement.
6. Verify repeated seeds, boundaries, instance transforms and regeneration. Preserve the editable source and report any unsupported operation.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

---
name: low-poly-modeling
description: Create stylized low-poly objects with strong silhouettes and efficient face materials.
---
# Low Poly Modeling

## Workflow
1. Establish object size, intended viewing distance, visual style and a face budget. Decide the budget before building.
2. List essential masses and silhouette features; remove details that cannot be seen at target scale.
3. Use tapered profiles, prisms, extrusions and deliberate faceting. Avoid generic spheres and boxes where a shaped mesh gives a stronger identity.
4. Define a small reusable material palette and assign it to meaningful face groups. Model a color boundary only where existing faces cannot express it.
5. Reserve bevels and extra segments for edges that visibly improve the form. Instance repeated parts (one prototype, the rest placed with instance, also sized, turned or recoloured) rather than building their geometry again.
6. Inspect front, side, rear, top and perspective views; compare face count and readability at expected display size. Measure runtime for repeated assets where possible.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

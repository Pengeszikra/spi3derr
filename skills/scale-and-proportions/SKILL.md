---
name: scale-and-proportions
description: Maintain dimensional consistency from microscopic structures to world-scale scenes.
---
# Scale And Proportions

## Workflow
1. Declare the unit and target dimensions; distinguish diameter, radius, length and circumference explicitly.
2. Establish a local coordinate frame and convert source units once. Keep transformations and scale factors explicit; do not assume all objects share a global up direction.
3. Compare bounding extents and important landmarks against the brief. Use relative ratios where absolute measurements are unavailable and label estimates.
4. Maintain human/object/environment scale throughout a scene unless stylization is requested. Distinguish actual size from display exaggeration in scientific work.
5. On curved worlds use a radial or surface-local frame for placement and elevation. Verify contact and orientation at several points on the surface.
6. Check small features and large extents for precision issues. Record tolerances suitable to the scale; avoid universal absolute thresholds.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

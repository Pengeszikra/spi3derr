---
name: character-modeling
description: Create proportionate stylized human and creature meshes with editable body parts.
---
# Character Modeling

## Workflow
1. Establish height, body proportions, pose and style before generating geometry. For creatures specify limb and eye count explicitly.
2. Block torso, pelvis, head and limbs using a consistent anatomical scale. Use shaped prismatic forms for a blocky style; do not default to spherical heads.
3. Shape jaw, facial planes, ears, hands and feet with intentional edges and minimal segments. Place features in three dimensions, not only in the front view.
4. Preserve left/right symmetry where appropriate; add deliberate asymmetry for pose or design. Place pivots at joints if movement is required.
5. Use face materials for skin, clothing, eyes and accessories. Do not paint details across unrelated surfaces or require UV maps.
6. Verify body proportions, limb count, connections, foot placement and all views. In scenes with multiple characters compare actual heights and eye levels.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

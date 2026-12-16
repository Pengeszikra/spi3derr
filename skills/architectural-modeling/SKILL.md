---
name: architectural-modeling
description: Build dimensionally coherent buildings, rooms and modular construction kits.
---
# Architectural Modeling

## Workflow
1. Establish units, floor heights, wall thicknesses, spans and circulation from the brief or available plans.
2. Model the envelope, floors, openings and roof before decoration. Give buildings complete backs and interiors when required by exploration.
3. Define reusable modules for walls, doors, windows and furniture with consistent dimensions and placement pivots.
4. Model each repeated element (window, door, column, baluster, stair step, roof tile, bay, storey module) once and place all the others with instance; keep them as named instances. Use face materials for wall finish, glazing, roof and structural elements; do not rely on facade textures to suggest openings.
5. Check door/head clearance, floor continuity, roof intersections and stairs. Review from inside and outside, including viewpoints not used in the presentation.
6. Distinguish visual models from structural engineering; do not assert load-bearing safety without qualified verification.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, group, ungroup, instance, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is, group a part that has pieces (group: its name then works wherever an object's does). Instances first: whenever a thing appears more than once (wheels, legs, bolts, windows, columns, steps, trees, leaves, rocks, atoms: any second copy), model ONE prototype (group it if it has pieces) and place every further one with a single instance call (copies: [{ at, scale, rotate_y, color }]; import_asset has its own copies); never build the same geometry again call by call. A sized, turned or recoloured variant is an instance too; model a second prototype only when the shape really differs. Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.

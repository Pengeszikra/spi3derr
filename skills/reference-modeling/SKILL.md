---
name: reference-modeling
description: Reconstruct recognizable objects from references with measured proportions and true three-dimensional form.
---
# Reference Modeling

## Workflow
1. Gather permitted reference views, known dimensions and major landmarks; distinguish observed facts from estimates. Calibrate references where possible.
2. Pick the construction strategy from the object: mirror, revolve, repeated modules, lofted sections or freeform surface.
3. Block out the major volumes at actual dimensions. Compare widths, heights, depths and relative positions before detailing.
4. Develop silhouette and depth together. Sample sections along the length; avoid a constant-thickness extrusion when the real object changes profile.
5. Place details by reference landmarks. Assign materials to the actual surfaces they represent; do not use a photograph as a substitute for geometry.
6. Review matched orthographic views and independent angles. When calibrated masks exist, optionally measure silhouette intersection-over-union. Set tolerances from the task, record deviations, and do not claim precision without evidence.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
